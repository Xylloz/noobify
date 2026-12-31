//! The text font, by name: one of noobify's own four, one of the free ones built into it, or
//! one already on this computer. A font from elsewhere is never taken in, and none is ever
//! sent: a theme says its font's name and nothing more, and where there is none of that name
//! JetBrains Mono stands in and Settings says so.
//!
//! Fonts differ in how tall, how wide and how thin their letters are at one size, and noobify's
//! rows are of a fixed height: each is measured from its own outlines and brought to about
//! the size of JetBrains Mono, its capitals in the middle of the line (see `fit`). A thin one is
//! drawn heavier (see `heft`). What asks for trust (an update, a crash report, a theme from a
//! file) is always in the font built into noobify, whatever is picked (see `theme::trusted`).

use crate::Locked;
use crate::config::{self, Config};
use crate::theme;
use eframe::egui::{self, FontData};
use eframe::epaint::text::{FontTweak, VariationCoords};
use skrifa::instance::{Location, LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider, Tag};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The font noobify comes in, built in whole: what stands in for any other.
pub const USUAL: &str = "JetBrains Mono";
/// The four `Config::font` counts, by the names a theme says them with.
const OLD: [&str; 4] = ["System", USUAL, "Cascadia Code", "Bahnschrift"];

/// One built into noobify, and its weights: files of their own, or the axis of one.
struct Bundled {
    name: &'static str,
    regular: &'static [u8],
    bold: &'static [u8],
    axis: Option<[f32; 2]>,
}

macro_rules! font {
    ($file:literal) => {
        include_bytes!(concat!("../assets/fonts/", $file, ".ttf"))
    };
}

/// (Under the SIL Open Font License, see `assets/fonts/OFL.txt`.)
static BUNDLED: [Bundled; 5] = [
    Bundled { name: "Inter", regular: font!("Inter-Regular"), bold: font!("Inter-SemiBold"), axis: None },
    Bundled { name: "Nunito", regular: font!("Nunito-Regular"), bold: font!("Nunito-SemiBold"), axis: None },
    Bundled { name: "Outfit", regular: font!("Outfit"), bold: font!("Outfit"), axis: Some([400.0, 600.0]) },
    Bundled { name: "Rubik", regular: font!("Rubik"), bold: font!("Rubik"), axis: Some([400.0, 600.0]) },
    Bundled { name: "Sora", regular: font!("Sora"), bold: font!("Sora"), axis: Some([400.0, 600.0]) },
];

pub fn bundled() -> impl Iterator<Item = &'static str> {
    BUNDLED.iter().map(|b| b.name)
}

/// Whether the font called `name` is one built into noobify.
pub fn is_built_in(name: &str) -> bool {
    bundled().chain([USUAL]).any(|n| n.eq_ignore_ascii_case(name))
}

/// The longest a font's name is, in letters.
const NAME_MOST: usize = 60;

/// `name` where it can be a font's: letters, digits and what fonts' names have between
/// them. Nothing that could be a path, a link or a file.
pub fn tidy(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '\'' | '&' | '(' | ')' | '+' | ',');
    let ok = !name.is_empty() && name.chars().count() <= NAME_MOST && name.chars().all(fits) && !name.contains("..") && name.chars().any(char::is_alphanumeric);
    ok.then(|| name.to_owned())
}

fn old(name: &str) -> Option<u8> {
    if name.eq_ignore_ascii_case("Segoe UI") {
        return Some(0);
    }
    OLD.iter().position(|o| o.eq_ignore_ascii_case(name)).map(|n| n as u8)
}

/// The font picked, by name; None for the usual one.
pub fn picked(cfg: &Config) -> Option<String> {
    if !cfg.font_name.is_empty() {
        return Some(cfg.font_name.clone());
    }
    Some(OLD[cfg.font.min(3) as usize]).filter(|n| *n != USUAL).map(str::to_owned)
}

/// Puts the font called `name` in the settings (None: the usual one).
pub fn put(cfg: &mut Config, name: Option<&str>) {
    let name = name.and_then(tidy).unwrap_or_else(|| USUAL.to_owned());
    match old(&name) {
        Some(n) => (cfg.font, cfg.font_name) = (n, String::new()),
        // (A noobify that doesn't know it is in the usual one.)
        None => (cfg.font, cfg.font_name) = (1, name),
    }
}

// ---- Measured, and brought to size ----

/// How tall JetBrains Mono's capitals are and how heavy its strokes, by which the others go.
const CAPITALS: std::ops::RangeInclusive<f32> = 0.66..=0.78;
const CAPITAL: f32 = 0.71;
/// The most room a letter takes on average, and the heights a row can have, in ems.
const WIDE_MOST: f32 = 0.62;
const ROW: std::ops::RangeInclusive<f32> = 1.12..=1.38;
/// How much of its room a letter of JetBrains Mono inks.
const INK: f32 = 0.277;
/// A share of that under which a font is thin, and the least there is a use in.
const THIN: f32 = 0.86;
const HAIRLINE: f32 = 0.3;
/// The largest file read for a text font (some with every script in them are 40 MB).
const FILE_MOST: u64 = 48 << 20;

/// What outlines cover, and how far they go.
#[derive(Default)]
struct Measure {
    at: [f32; 2],
    from: [f32; 2],
    area: f32,
    top: f32,
    reach: f32,
}

impl Measure {
    fn line(&mut self, x: f32, y: f32) {
        self.area += (self.at[0] * y - x * self.at[1]) / 2.0;
        self.at = [x, y];
        self.top = self.top.max(y);
        self.reach = self.reach.max(x.abs()).max(y.abs());
    }

    fn curve(&mut self, at: impl Fn(f32) -> [f32; 2]) {
        for i in 1..=6 {
            let [x, y] = at(i as f32 / 6.0);
            self.line(x, y);
        }
    }
}

impl OutlinePen for Measure {
    fn move_to(&mut self, x: f32, y: f32) {
        (self.at, self.from) = ([x, y], [x, y]);
        self.top = self.top.max(y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.line(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let [ax, ay] = self.at;
        self.curve(|t| {
            let of = |a: f32, b: f32, c: f32| a * (1.0 - t).powi(2) + 2.0 * b * t * (1.0 - t) + c * t * t;
            [of(ax, cx, x), of(ay, cy, y)]
        });
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let [sx, sy] = self.at;
        self.curve(|t| {
            let u = 1.0 - t;
            let of = |s: f32, a: f32, b: f32, e: f32| s * u * u * u + 3.0 * a * t * u * u + 3.0 * b * t * t * u + e * t * t * t;
            [of(sx, ax, bx, x), of(sy, ay, by, y)]
        });
    }
    fn close(&mut self) {
        let [x, y] = self.from;
        self.line(x, y);
    }
}

/// A face as it is, in ems.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    em: f32,
    capital: f32,
    wide: f32,
    /// The part of its letters' room (as wide as they are, as tall as its capitals) that
    /// is inked.
    ink: f32,
    /// Its line: above the baseline, below it (positive), and between lines.
    line: [f32; 3],
}

/// The face of `font` at `at` measured; None where it isn't one to read in: letters missing,
/// empty (a font of pictures or blanks), or far out of any shape.
fn shape(font: &FontRef, at: LocationRef) -> Option<Shape> {
    let metrics = font.metrics(Size::unscaled(), at);
    let em = f32::from(metrics.units_per_em);
    if !(16.0..=16384.0).contains(&em) {
        return None;
    }
    let (letters, outlines, advances) = (font.charmap(), font.outline_glyphs(), font.glyph_metrics(Size::unscaled(), at));
    let one = |c: char| {
        let id = letters.map(c)?;
        let mut m = Measure::default();
        outlines.get(id)?.draw(DrawSettings::unhinted(Size::unscaled(), at), &mut m).ok()?;
        let wide = advances.advance_width(id)?;
        (m.area.abs() > 0.0 && wide > 0.0 && wide < 4.0 * em && m.reach < 4.0 * em).then_some((m, wide))
    };
    // (Every letter and digit there, and words' worth of them measured.)
    if !('a'..='z').chain('A'..='Z').chain('0'..='9').all(|c| letters.map(c).is_some_and(|g| g.to_u32() != 0)) {
        return None;
    }
    let capital = one('H')?.0.top / em;
    if !(0.2..=1.5).contains(&capital) {
        return None;
    }
    let (mut area, mut wide, mut count) = (0.0, 0.0, 0.0);
    for c in "etaoinshrdluwmcg".chars() {
        let (m, w) = one(c)?;
        (area, wide, count) = (area + m.area.abs() / (em * em), wide + w / em, count + 1.0);
    }
    Some(Shape { em, capital, wide: wide / count, ink: area / (wide * capital), line: [metrics.ascent / em, -metrics.descent / em, metrics.leading / em] })
}

/// How a face is drawn to sit in noobify's rows: how much larger, and the line it asks for in
/// ems of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Fit {
    scale: f32,
    ascent: f32,
    descent: f32,
}

fn fit(s: &Shape) -> Fit {
    let scale = if CAPITALS.contains(&s.capital) { 1.0 } else { CAPITAL / s.capital };
    let scale = scale.min(WIDE_MOST / s.wide);
    let row = (s.line.iter().sum::<f32>() * scale).clamp(*ROW.start(), *ROW.end()) / scale;
    // Its capitals in the middle of it.
    let ascent = (row + s.capital) / 2.0;
    Fit { scale, ascent, descent: row - ascent }
}

/// How much heavier the soft edges of its letters are drawn, as a part of the usual exponent
/// (see `theme::visuals`): 1 for a font as heavy as the usual one, less the thinner it is.
fn heft(ink: f32) -> f32 {
    let k = ((ink / INK - HAIRLINE) / (THIN - HAIRLINE)).clamp(0.0, 1.0);
    egui::lerp(0.42..=1.0, k)
}

/// A font ready to be drawn in, and its `heft`.
pub(crate) struct Fitted {
    pub data: FontData,
    pub heft: f32,
}

fn at_weight(font: &FontRef, weight: Option<f32>) -> Location {
    font.axes().location(weight.map(|w| ("wght", w)))
}

/// The face `index` of `bytes`, brought to size. Its line is written in a copy kept in memory:
/// the font's own file is only ever read.
pub(crate) fn fitted(bytes: &[u8], index: u32, weight: Option<f32>) -> Option<Fitted> {
    let font = FontRef::from_index(bytes, index).ok()?;
    let at = at_weight(&font, weight);
    let shape = shape(&font, LocationRef::from(&at))?;
    let fit = fit(&shape);
    let mut copy = bytes.to_vec();
    lined(&mut copy, index, &fit, shape.em)?;
    without_icons(&mut copy, index);
    let coords = weight.map_or_else(VariationCoords::default, |w| VariationCoords::new([(Tag::new(b"wght"), w)]));
    let mut data = FontData::from_owned(copy).tweak(FontTweak { scale: fit.scale, coords, ..FontTweak::default() });
    data.index = index;
    Some(Fitted { data, heft: heft(shape.ink) })
}

/// Where fonts have signs of their own making, and noobify its icons.
const ICONS: [std::ops::RangeInclusive<u32>; 2] = [0xe000..=0xf8ff, 0xf_0000..=0x10_ffff];

/// `font` without signs where noobify's icons are.
pub(crate) fn iconless(font: FontData) -> FontData {
    let (index, mut copy) = (font.index, (*font.font).as_ref().to_vec());
    let cut = without_icons(&mut copy, index);
    if !cut {
        return font;
    }
    let mut cut = FontData::from_owned(copy).tweak(font.tweak.clone());
    cut.index = index;
    cut
}

/// Has face `index` of `bytes` say nothing of the signs it has where noobify's icons are, which
/// were drawn in their place. Whether any was cut; a font whose letters are there too keeps
/// them.
fn without_icons(bytes: &mut Vec<u8>, index: u32) -> bool {
    let mut cut = bytes.clone();
    let any = cut_icons(&mut cut, index).unwrap_or(false);
    let reads = any && FontRef::from_index(&cut, index).is_ok_and(|font| ['a', 'Z', '0'].iter().all(|c| font.charmap().map(*c).is_some()));
    if reads {
        *bytes = cut;
    }
    reads
}

/// `without_icons` in the font's own table of its characters (`cmap`): each run of them there
/// is ended before it begins.
fn cut_icons(bytes: &mut [u8], index: u32) -> Option<bool> {
    let long = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?));
    let short = |b: &[u8], at: usize| Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?));
    let start = if bytes.get(..4)? == b"ttcf" { long(bytes, 12 + 4 * index as usize)? as usize } else { 0 };
    let entry = (0..usize::from(short(bytes, start + 4)?)).map(|i| start + 12 + 16 * i).find(|e| bytes.get(*e..e + 4) == Some(b"cmap"))?;
    let cmap = long(bytes, entry + 8)? as usize;
    let icons = |from: u32, to: u32| from <= to && ICONS.iter().any(|i| i.contains(&from) && i.contains(&to));
    let mut any = false;
    for n in 0..usize::from(short(bytes, cmap + 2)?) {
        let table = cmap.checked_add(long(bytes, cmap + 4 + 8 * n + 4)? as usize)?;
        match short(bytes, table)? {
            4 => {
                let runs = usize::from(short(bytes, table + 6)?) / 2;
                let (ends, starts) = (table + 14, table + 16 + 2 * runs);
                for i in 0..runs {
                    let (from, to) = (short(bytes, starts + 2 * i)?, short(bytes, ends + 2 * i)?);
                    if icons(from.into(), to.into()) {
                        bytes.get_mut(starts + 2 * i..starts + 2 * i + 2)?.copy_from_slice(&(to + 1).to_be_bytes());
                        any = true;
                    }
                }
            }
            12 => {
                for i in 0..(long(bytes, table + 12)? as usize).min(bytes.len() / 12) {
                    let at = table + 16 + 12 * i;
                    let (from, to) = (long(bytes, at)?, long(bytes, at + 4)?);
                    if icons(from, to) {
                        bytes.get_mut(at..at + 4)?.copy_from_slice(&(to + 1).to_be_bytes());
                        any = true;
                    }
                }
            }
            _ => {}
        }
    }
    Some(any)
}

/// Writes `fit`'s line into the tables of face `index` that say it (`hhea` and `OS/2`).
fn lined(bytes: &mut [u8], index: u32, fit: &Fit, em: f32) -> Option<()> {
    let long = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let start = if bytes.get(..4)? == b"ttcf" { long(bytes, 12 + 4 * index as usize)? } else { 0 };
    let count = u16::from_be_bytes(bytes.get(start + 4..start + 6)?.try_into().ok()?);
    let unit = |v: f32| (v * em).round().clamp(-32767.0, 32767.0) as i16;
    let (up, down) = (unit(fit.ascent), unit(fit.descent));
    let mut said = false;
    for i in 0..usize::from(count) {
        let entry = start + 12 + 16 * i;
        let (tag, at) = (bytes.get(entry..entry + 4)?.to_owned(), long(bytes, entry + 8)?);
        let (from, values): (usize, &[i16]) = match &tag[..] {
            b"hhea" => (4, &[up, -down, 0]),
            // (Typographic, and then Windows' own two, which count down as up.)
            b"OS/2" => (68, &[up, -down, 0, up, down]),
            _ => continue,
        };
        for (n, v) in values.iter().enumerate() {
            let to = at.checked_add(from + 2 * n)?;
            bytes.get_mut(to..to + 2)?.copy_from_slice(&v.to_be_bytes());
        }
        said |= tag == b"hhea";
    }
    said.then_some(())
}

// ---- Those on this computer ----

/// A face of a file.
#[derive(Clone, PartialEq, Debug)]
struct Face {
    path: Arc<PathBuf>,
    index: u32,
    weight: f32,
    /// It has a weight for the asking, from and to.
    axis: Option<[f32; 2]>,
    narrow: bool,
}

/// A family there is on this computer.
#[derive(Clone, PartialEq, Debug)]
pub struct Family {
    pub name: String,
    faces: Vec<Face>,
}

/// The most files looked in, the most faces of one, and how deep in the fonts' folders.
const FILES: usize = 6000;
const FACES: u32 = 48;
const DEEP: usize = 6;

impl Family {
    /// Its face nearest to `weight`, and the weight to ask it for.
    fn near(&self, weight: f32) -> Option<(&Face, Option<f32>)> {
        let held = |f: &Face| f.axis.map_or(f.weight, |[from, to]| weight.clamp(from, to));
        let face = self.faces.iter().min_by(|a, b| (a.narrow, (held(a) - weight).abs()).partial_cmp(&(b.narrow, (held(b) - weight).abs())).unwrap_or(std::cmp::Ordering::Equal))?;
        Some((face, face.axis.map(|_| held(face))))
    }
}

/// The faces of the file at `path` a text can be set in, each with its family's name.
fn faces(path: &Path) -> Vec<(String, Face)> {
    let Ok(file) = std::fs::File::open(path) else { return Vec::new() };
    if !file.metadata().is_ok_and(|m| m.is_file() && (100..=FILE_MOST).contains(&m.len())) {
        return Vec::new();
    }
    // Safe enough: as `theme::mapped`.
    let Ok(map) = (unsafe { memmap2::Mmap::map(&file) }) else { return Vec::new() };
    let path = Arc::new(path.to_owned());
    let many = if map.get(..4) == Some(b"ttcf") { map.get(8..12).map_or(0, |n| u32::from_be_bytes([n[0], n[1], n[2], n[3]])) } else { 1 };
    let one = |index: u32| {
        let font = FontRef::from_index(&map, index).ok()?;
        let looks = font.attributes();
        if looks.style != skrifa::attribute::Style::Normal {
            return None;
        }
        let name = [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME].into_iter().find_map(|id| font.localized_strings(id).english_or_first())?;
        let name = tidy(&name.chars().take(NAME_MOST + 1).collect::<String>())?;
        let axis = font.axes().get_by_tag(Tag::new(b"wght")).map(|a| [a.min_value(), a.max_value()]).filter(|[a, b]| a.is_finite() && b.is_finite() && a < b);
        let at = at_weight(&font, axis.map(|[a, b]| 400f32.clamp(a, b)));
        shape(&font, LocationRef::from(&at))?;
        Some((name, Face { path: path.clone(), index, weight: looks.weight.value(), axis, narrow: looks.stretch != skrifa::attribute::Stretch::NORMAL }))
    };
    (0..many.min(FACES)).filter_map(one).collect()
}

/// Every family in `dirs`, by name. A file that is no font, or a damaged one, is passed over.
fn families_in(dirs: &[PathBuf]) -> Vec<Family> {
    let mut left = FILES;
    let mut seen = std::collections::HashSet::new();
    let mut folders: Vec<(PathBuf, usize)> = dirs.iter().rev().map(|d| (d.clone(), 0)).collect();
    let mut all: std::collections::BTreeMap<String, Family> = Default::default();
    while let Some((folder, deep)) = folders.pop() {
        // (A folder listed twice, or that links back to one it is in, is read once.)
        let Ok(real) = folder.canonicalize() else { continue };
        if !seen.insert(real) {
            continue;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if deep < DEEP {
                    folders.push((path, deep + 1));
                }
                continue;
            }
            let known = path.extension().and_then(|x| x.to_str()).is_some_and(|x| ["ttf", "otf", "ttc", "otc"].iter().any(|k| x.eq_ignore_ascii_case(k)));
            if !known {
                continue;
            }
            if left == 0 {
                return all.into_values().collect();
            }
            left -= 1;
            for (name, face) in faces(&path) {
                all.entry(name.to_lowercase()).or_insert_with(|| Family { name, faces: Vec::new() }).faces.push(face);
            }
        }
    }
    all.into_values().collect()
}

static FOUND: Mutex<Option<Arc<Vec<Family>>>> = Mutex::new(None);

/// The families on this computer, once they have been looked for; asked for the first time,
/// that begins, off this thread.
pub fn families(ctx: &egui::Context) -> Option<Arc<Vec<Family>>> {
    static LOOKING: AtomicBool = AtomicBool::new(false);
    if let Some(found) = FOUND.locked().clone() {
        return Some(found);
    }
    if !LOOKING.swap(true, Ordering::Relaxed) {
        let ctx = ctx.clone();
        crate::pool::spawn(move || {
            let found = families_in(&theme::font_dirs(config::home_dir()));
            *FOUND.locked() = Some(Arc::new(found));
            if stands_in().is_some() {
                install(&ctx);
            }
            ctx.request_repaint();
        });
    }
    None
}

/// The font called `name` (not one of the four), regular and heavier.
fn load(name: &str) -> Option<[Option<Fitted>; 2]> {
    if let Some(b) = BUNDLED.iter().find(|b| b.name.eq_ignore_ascii_case(name)) {
        let of = |bytes: &'static [u8], n: usize| fitted(bytes, 0, b.axis.map(|a| a[n]));
        return Some([of(b.regular, 0), of(b.bold, 1)]);
    }
    let found = FOUND.locked().clone()?;
    let family = found.iter().find(|f| f.name.eq_ignore_ascii_case(name))?;
    let read = |(face, weight): (&Face, Option<f32>)| fitted(&std::fs::File::open(&*face.path).and_then(|f| crate::decode::at_most(f, FILE_MOST)).ok()?, face.index, weight);
    let (regular, bold) = (family.near(400.0)?, family.near(650.0)?);
    let regular_font = read(regular)?;
    // (One weight alone: its titles are in it too.)
    let heavier = (bold != regular).then(|| read(bold)).flatten();
    Some([Some(regular_font), heavier])
}

/// The name asked for that isn't here, while the usual font stands in for it.
static MISSING: Mutex<Option<String>> = Mutex::new(None);
static HEFT: AtomicU32 = AtomicU32::new(0x3f80_0000);

pub fn stands_in() -> Option<String> {
    MISSING.locked().clone()
}

/// The `heft` of the font there is.
pub fn heft_now() -> f32 {
    f32::from_bits(HEFT.load(Ordering::Relaxed))
}

/// The overlay's text and its heavier cut.
pub const OVERLAY: [&str; 2] = ["overlay", "overlay-bold"];

/// The overlay's two families: whatever the window itself is in, picked or not.
fn for_overlay(fonts: &mut egui::FontDefinitions) {
    let own = [egui::FontFamily::Proportional, egui::FontFamily::Name("bold".into())];
    for (name, own) in OVERLAY.into_iter().zip(own) {
        let list = fonts.families.get(&own).cloned().unwrap_or_default();
        fonts.families.insert(egui::FontFamily::Name(name.into()), list);
    }
}

/// Puts the font picked on, or the usual one while it isn't found.
pub fn install(ctx: &egui::Context) {
    install_as(ctx, config::load());
}

/// `install`, by the settings `cfg`.
fn install_as(ctx: &egui::Context, cfg: Config) {
    // `--font N` on the command line overrides the setting, for trying one out.
    let said = crate::args::all().skip_while(|a| a != "--font").nth(1);
    let number = said.as_ref().and_then(|n| n.parse::<u8>().ok());
    let name = match (&said, number) {
        (_, Some(_)) => String::new(),
        (Some(name), None) => name.clone(),
        _ => cfg.font_name,
    };
    let other = if name.is_empty() { None } else { load(&name) };
    let missing = !name.is_empty() && other.is_none();
    *MISSING.locked() = missing.then_some(name);
    let choice = if missing || other.is_some() { 1 } else { number.unwrap_or(cfg.font) };
    let (mut fonts, heft) = theme::fonts_with(choice, other);
    for_overlay(&mut fonts);
    HEFT.store(heft.to_bits(), Ordering::Relaxed);
    ctx.set_fonts(fonts);
    theme::style(ctx, theme::pal());
    if missing {
        families(ctx);
    }
}

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod tests;
