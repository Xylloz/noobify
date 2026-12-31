//! The listener's saved themes: a whole look each (its colours, what is behind the tiles,
//! the glass over it and how all of it moves) under a name, in a file of its own in
//! `themes` beside the settings. Picking one puts all of that back at once. A picture or
//! loop is not in the file: it is kept once, by what is in it, for every theme that has it
//! (see `own_wallpaper`).

use crate::Locked;
use crate::config::{self, Config};
use crate::feel::Feel;
use crate::hue::ColorMotion;
use crate::fonts;
use crate::overlay::look::Preset;
use crate::own_wallpaper::{self, OwnBackdrop};
use crate::theme::{self, Behind, ThemeOverrides};
use crate::wall::Extras;
use eframe::egui;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Everything Appearance says of how noobify looks, for one theme.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Look {
    pub theme: u8,
    pub colors: ThemeOverrides,
    pub backdrop: Behind,
    pub picture_colors: bool,
    /// The picture or loop behind it, where that is what is.
    pub media: OwnBackdrop,
    pub motion: ColorMotion,
    /// Its corners, the room between its parts and their edges.
    pub feel: Feel,
    /// Its text font by name, where it isn't the usual one (see `fonts`).
    pub font: Option<String>,
    /// The overlay's layout and surface that go with it, where the listener put them in.
    pub overlay: Option<Preset>,
}

impl Look {
    pub fn of(cfg: &Config) -> Self {
        let media = if cfg.backdrop == Behind::Media { cfg.own_wallpaper.clone() } else { OwnBackdrop::default() };
        Self { theme: cfg.theme, colors: cfg.theme_colors, backdrop: cfg.backdrop, picture_colors: cfg.picture_colors, media, motion: cfg.color_motion, feel: cfg.feel, font: fonts::picked(cfg), overlay: cfg.overlay.with_themes.then(|| Preset::of(&cfg.overlay)) }
    }

    /// Puts it in the settings. (Their own picture stays theirs under a theme without one.)
    pub fn put(&self, cfg: &mut Config) {
        (cfg.theme, cfg.theme_colors, cfg.backdrop) = (self.theme, self.colors, self.backdrop);
        (cfg.picture_colors, cfg.color_motion) = (self.picture_colors, self.motion);
        cfg.feel = self.feel;
        fonts::put(cfg, self.font.as_deref());
        if self.backdrop == Behind::Media {
            cfg.own_wallpaper = self.media.clone();
        }
        // (Never where the overlay is, whether it is on, its shortcuts or its click-through.)
        if let Some(preset) = self.overlay {
            preset.put(&mut cfg.overlay);
        }
    }

    pub fn json(&self) -> Value {
        let mut out = json!({ "list": config::THEME_LIST, "theme": self.theme, "colors": self.colors, "backdrop": self.backdrop });
        if self.picture_colors {
            out["picture_colors"] = true.into();
        }
        if self.backdrop == Behind::Media {
            out["media"] = json!(self.media);
        }
        if !self.motion.is_default() {
            out["motion"] = json!(self.motion);
        }
        if !self.feel.is_default() {
            out["feel"] = json!(self.feel);
        }
        if let Some(font) = &self.font {
            out["font"] = font.clone().into();
        }
        if let Some(preset) = self.overlay {
            out["overlay"] = json!(preset);
        }
        out
    }

    /// Read back, whatever is there: what makes no sense is as it starts. None for a theme
    /// this noobify doesn't have (from a newer one).
    pub fn read(v: &Value) -> Option<Self> {
        let part = |key: &str| v.get(key).cloned().unwrap_or(Value::Null);
        let number = v.get("theme")?.as_u64().and_then(|n| u8::try_from(n).ok()).filter(|n| theme::numbered(*n).is_some())?;
        let now = theme::now(number);
        let mut colors: ThemeOverrides = serde_json::from_value(part("colors")).unwrap_or_default();
        colors.kept = colors.kept.or(now.kept);
        let motion = serde_json::from_value(part("motion")).unwrap_or_default();
        let feel = serde_json::from_value(part("feel")).unwrap_or_default();
        let font = part("font").as_str().and_then(fonts::tidy).filter(|f| f != fonts::USUAL);
        // (A layout or a surface this noobify doesn't know: none, not another.)
        let overlay = serde_json::from_value(part("overlay")).ok();
        let backdrop = v.get("backdrop").and_then(|b| serde_json::from_value(b.clone()).ok()).or(now.backdrop).unwrap_or_default();
        let picture_colors = v.get("picture_colors").and_then(|p| p.as_bool()).unwrap_or(now.picture_colors);
        Some(Self { theme: now.theme, colors, backdrop, picture_colors, media: serde_json::from_value(part("media")).unwrap_or_default(), motion, feel, font, overlay })
    }

    /// Its three colours as the pickers show a theme: its background and its accents.
    pub fn swatch(&self) -> [egui::Color32; 3] {
        let p = theme::shown_in(self.theme, self.backdrop, &self.colors);
        [p.bg, p.accent, p.accent2]
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Saved {
    /// Its file's name, made up and never shown.
    pub id: String,
    pub name: String,
    pub look: Look,
    /// Its maker's note, and the wallpaper it goes with.
    pub extras: Extras,
}

/// The longest a name (or an author's) is, in letters, and how many themes are kept.
pub const NAME_MOST: usize = 40;
const MOST: usize = 200;
/// The most a theme's file is read for.
pub const FILE_MOST: u64 = 64 * 1024;

/// `name` as it can be shown on one line: no line breaks, nothing unseen, nothing that turns
/// the words round it about, no longer than `NAME_MOST`.
pub fn tidy_name(name: &str) -> String {
    tidy_line(name, NAME_MOST)
}

/// `tidy_name`, no longer than `most`.
pub fn tidy_line(name: &str, most: usize) -> String {
    let unseen = |c: &char| c.is_control() || matches!(*c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{61c}' | '\u{e0000}'..='\u{e007f}');
    let spaced: String = name.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !unseen(c)).collect();
    let words = spaced.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    words.chars().take(most).collect::<String>().trim_end().to_owned()
}

fn folder() -> PathBuf {
    config::dir().join("themes")
}

fn ours(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A saved theme's file read: Err when it is there and can't be.
fn read(path: &Path) -> Result<Option<Saved>, ()> {
    let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")).filter(|id| ours(id)) else { return Ok(None) };
    let bytes = std::fs::File::open(path).and_then(|f| crate::decode::at_most(f, FILE_MOST)).map_err(|_| ())?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
    let look = Look::read(&v).ok_or(())?;
    let name = Some(tidy_name(v.get("name").and_then(|n| n.as_str()).unwrap_or_default())).filter(|n| !n.is_empty()).unwrap_or_else(|| "Untitled".into());
    Ok(Some(Saved { id: id.to_owned(), name, look, extras: Extras::read(&v).unwrap_or_default() }))
}

/// Those in `folder`, by name, and whether each could be read.
fn all_in(folder: &Path) -> (Vec<Saved>, bool) {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => return (Vec::new(), e.kind() == std::io::ErrorKind::NotFound),
    };
    let (mut out, mut whole) = (Vec::new(), true);
    for entry in entries {
        match entry.map_err(|_| ()).and_then(|e| read(&e.path())) {
            Ok(saved) => out.extend(saved),
            Err(()) => whole = false,
        }
    }
    out.sort_by_cached_key(|s| (s.name.to_lowercase(), s.id.clone()));
    (out, whole)
}

/// The shelf as last read: the pickers ask at every frame.
static SHELF: Mutex<Option<std::sync::Arc<Vec<Saved>>>> = Mutex::new(None);

pub fn all() -> std::sync::Arc<Vec<Saved>> {
    SHELF.locked().get_or_insert_with(|| std::sync::Arc::new(all_in(&folder()).0)).clone()
}

pub fn by_id(id: &str) -> Option<Saved> {
    all().iter().find(|s| s.id == id).cloned()
}

/// The copies the saved themes name (see `own_wallpaper::tidy`); None if any of the files
/// can't be read, as it might name one more.
pub fn files_named() -> Option<HashSet<String>> {
    files_named_in(&folder())
}

pub(crate) fn files_named_in(folder: &Path) -> Option<HashSet<String>> {
    let (all, whole) = all_in(folder);
    whole.then(|| all.iter().filter_map(|s| s.look.media.file().map(str::to_owned)).collect())
}

fn write(saved: &Saved) -> Result<(), String> {
    let mut v = saved.look.json();
    v["name"] = saved.name.clone().into();
    saved.extras.put(&mut v);
    let folder = folder();
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    let done = std::fs::create_dir_all(&folder).and_then(|()| config::save(folder.join(format!("{}.json", saved.id)), text));
    *SHELF.locked() = None;
    done.map_err(|_| "The theme couldn't be saved: is the disk full?".to_owned())
}

/// `name`, or with a number after it where there is one of that name.
fn another(name: &str) -> String {
    let all = all();
    let taken = |n: &str| all.iter().any(|s| s.name.to_lowercase() == n.to_lowercase());
    if !taken(name) {
        return name.to_owned();
    }
    (2..).map(|n| format!("{} {n}", name.chars().take(NAME_MOST - 4).collect::<String>().trim_end())).find(|n| !taken(n)).unwrap_or_default()
}

/// Saves `look` as a new theme called `name`.
pub fn create(name: &str, look: Look) -> Result<Saved, String> {
    create_with(name, look, Extras::default())
}

/// `create`, with what goes with it.
pub fn create_with(name: &str, look: Look, extras: Extras) -> Result<Saved, String> {
    if all().len() >= MOST {
        return Err(format!("There are {MOST} saved themes already. Delete one first"));
    }
    let mut id = [0u8; 8];
    getrandom::getrandom(&mut id).map_err(|e| e.to_string())?;
    let name = Some(tidy_name(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "My theme".into());
    let saved = Saved { id: id.iter().map(|b| format!("{b:02x}")).collect(), name: another(&name), look, extras };
    write(&saved)?;
    Ok(saved)
}

pub fn rename(id: &str, name: &str) -> Result<(), String> {
    let name = tidy_name(name);
    let Some(saved) = by_id(id).filter(|s| !name.is_empty() && s.name != name) else { return Ok(()) };
    // (Its own name in other letters is no other theme's.)
    let name = if saved.name.to_lowercase() == name.to_lowercase() { name } else { another(&name) };
    write(&Saved { name, ..saved })
}

/// Saves the look there is now over the theme's own.
pub fn replace(id: &str, look: Look) -> Result<(), String> {
    let held = own_wallpaper::one_at_a_time();
    let Some(saved) = by_id(id) else { return Ok(()) };
    write(&Saved { look, ..saved })?;
    own_wallpaper::tidy(&held);
    Ok(())
}

pub fn duplicate(id: &str) -> Result<(), String> {
    let Some(saved) = by_id(id) else { return Ok(()) };
    create_with(&saved.name, saved.look, saved.extras).map(drop)
}

/// Deletes it, and its picture or loop if nothing else has that.
pub fn delete(id: &str) -> Result<(), String> {
    let held = own_wallpaper::one_at_a_time();
    if !ours(id) {
        return Ok(());
    }
    let gone = std::fs::remove_file(folder().join(format!("{id}.json")));
    *SHELF.locked() = None;
    match gone {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err("The theme couldn't be deleted".to_owned()),
        _ => own_wallpaper::tidy(&held),
    }
    Ok(())
}

/// The saved theme last picked, and whether it was changed since.
pub fn picked(cfg: &Config) -> Option<(Saved, bool)> {
    let saved = by_id(&cfg.saved_theme)?;
    let now = Look::of(cfg);
    // (The overlay's part is no change while themes aren't to carry it.)
    let changed = saved.look != Look { overlay: now.overlay.or(saved.look.overlay), ..now };
    Some((saved, changed))
}

/// Puts `look` on (the saved theme `id`'s, if it is one) exactly as it is: in the settings,
/// and what draws it told. What was on before it is kept for a way back, unless it is saved.
pub fn wear(look: &Look, id: &str) {
    put_on(look, |c| crate::layers::wear(c, look, id));
}

/// Puts the saved theme on beneath whatever the listener set themselves (see `layers`).
pub fn pick(saved: &Saved) {
    put_on(&saved.look, |c| {
        crate::layers::pick_saved(c, &saved.look, &saved.id);
    });
}

fn put_on(look: &Look, on: impl FnOnce(&mut Config)) {
    let held = own_wallpaper::one_at_a_time();
    let before = config::load();
    // (With the overlay's look, where this one changes that.)
    let was = Look { overlay: look.overlay.map(|_| Preset::of(&before.overlay)), ..Look::of(&before) };
    let shelved = all().iter().any(|s| s.look == was);
    config::update(|c| {
        if was != *look {
            c.look_before = (!shelved).then(|| was.clone());
        }
        on(c);
    });
    // (Never where the overlay is, nor whether it is on.)
    if let Some(preset) = look.overlay {
        crate::overlay::change(|k| preset.put(k));
    }
    shown();
    own_wallpaper::tidy(&held);
}

/// Changes the layers themselves (a reset, an undo, a remix), and shows what they come to.
pub fn relayer(change: impl FnOnce(&mut Config)) {
    let held = own_wallpaper::one_at_a_time();
    let was = Preset::of(&config::load().overlay);
    config::update(change);
    let now = Preset::of(&config::load().overlay);
    if now != was {
        crate::overlay::change(|k| now.put(k));
    }
    shown();
    own_wallpaper::tidy(&held);
}

/// Tells what draws the look what the settings say of it. (Its colours are `App::retheme`'s.)
fn shown() {
    let cfg = config::load();
    crate::hue::set(cfg.color_motion);
    crate::feel::show(cfg.feel);
    own_wallpaper::show(cfg.own_wallpaper);
}

/// Dusk, Moss and Nord are no longer in the pickers: worn as this noobify is first opened,
/// one is put on the shelf too, so trying another theme never loses it.
pub fn shelve_kept() {
    let cfg = config::load();
    let Some(kept) = cfg.theme_colors.kept.filter(|_| !cfg.kept_shelved) else { return };
    if let Ok(saved) = create(theme::theme(kept).name, Look::of(&cfg)) {
        config::update(|c| {
            c.kept_shelved = true;
            crate::layers::saved_as(c, &saved.look, &saved.id);
        });
    }
}

/// `Look` in config.json, read leniently: none that can be read is none.
impl serde::Serialize for Look {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.json().serialize(s)
    }
}

pub fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Look>, D::Error> {
    Ok(Look::read(&<Value as serde::Deserialize>::deserialize(d)?))
}

#[cfg(test)]
#[path = "themes_tests.rs"]
pub(crate) mod tests;
