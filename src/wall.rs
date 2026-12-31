//! The Wallpaper Engine wallpaper a theme goes with, by its number on the Steam Workshop or
//! by the name of one that comes with Wallpaper Engine; and the note its maker left with it.
//! Both go in a theme's file and its card, so both come from anyone: a number is digits, a
//! name is letters, digits, `_` and `-`, and there is nothing else either can say. Where
//! that wallpaper is on this computer is looked up here, never read from a theme.

use crate::Locked;
use crate::themes::tidy_line;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Wallpaper Engine's number on Steam.
const APP: &str = "431960";
/// The longest a note, a wallpaper's title and the name of one that comes with it are.
pub const NOTE_MOST: usize = 140;
const TITLE_MOST: usize = 80;
const NAME_MOST: usize = 64;

/// Where a wallpaper is from. (Made by `workshop` and `stock` alone, which check it.)
#[derive(Clone, PartialEq, Eq, Debug)]
enum From {
    Workshop(u64),
    Stock(String),
}

fn workshop(id: &str) -> Option<From> {
    (id.len() <= 20 && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.parse().ok()).flatten().map(From::Workshop)
}

fn stock(name: &str) -> Option<From> {
    ((1..=NAME_MOST).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))).then(|| From::Stock(name.to_owned()))
}

/// A wallpaper named in a theme.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Wall {
    from: From,
    pub title: String,
}

impl Wall {
    fn new(from: From, title: &str) -> Self {
        Self { from, title: title_of(title) }
    }

    pub fn json(&self) -> Value {
        match &self.from {
            From::Workshop(id) => json!({ "workshop_id": id.to_string(), "title": self.title }),
            From::Stock(name) => json!({ "default": name, "title": self.title }),
        }
    }

    /// Read back: None for anything but a number of the Workshop's or a plain name.
    pub fn read(v: &Value) -> Option<Self> {
        let of = |key: &str| v.get(key).map(|s| s.as_str());
        let from = match (of("workshop_id"), of("default")) {
            (Some(Some(id)), None) => workshop(id),
            (None, Some(Some(name))) => stock(name),
            _ => None,
        }?;
        Some(Self::new(from, v.get("title").and_then(Value::as_str).unwrap_or_default()))
    }

    /// Its page on the Steam Workshop, for one that has one.
    pub fn page(&self) -> Option<String> {
        let From::Workshop(id) = &self.from else { return None };
        Some(format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}"))
    }

    /// Opens that page in Steam.
    pub fn open_page(&self) {
        if let From::Workshop(id) = &self.from {
            crate::remote::open_in_steam(*id);
        }
    }

    /// Its project on this computer, where it is installed: inside the very folder Wallpaper
    /// Engine keeps such wallpapers in, whatever links there are on the way.
    fn there(&self, libraries: &[PathBuf]) -> Option<PathBuf> {
        let (kept, name) = match &self.from {
            From::Workshop(id) => (format!("steamapps/workshop/content/{APP}"), id.to_string()),
            From::Stock(name) => ("steamapps/common/wallpaper_engine/projects/defaultprojects".to_owned(), name.clone()),
        };
        libraries.iter().find_map(|library| {
            let root = library.join(&kept).canonicalize().ok()?;
            let project = root.join(&name).join("project.json").canonicalize().ok()?;
            (project.starts_with(&root) && project != root && project.is_file()).then_some(project)
        })
    }

    /// Whether it can be put on the desktop from here. (Asked at every frame it is shown in:
    /// looked for again every few seconds.)
    pub fn here(&self) -> bool {
        static LAST: Mutex<Option<(Instant, From, bool)>> = Mutex::new(None);
        let mut last = LAST.locked();
        if let Some((at, from, here)) = &*last
            && *from == self.from
            && at.elapsed() < Duration::from_secs(5)
        {
            return *here;
        }
        let here = self.asks(&crate::wallpaper::libraries()).is_some();
        *last = Some((Instant::now(), self.from.clone(), here));
        here
    }

    /// Wallpaper Engine's program, and what it is asked to put this wallpaper on with (its own
    /// command line, <https://help.wallpaperengine.io/en/functionality/cli.html>).
    fn asks(&self, libraries: &[PathBuf]) -> Option<(PathBuf, [std::ffi::OsString; 4])> {
        let project = self.there(libraries)?;
        let program = libraries.iter().find_map(|library| {
            let root = library.join("steamapps/common/wallpaper_engine").canonicalize().ok()?;
            ["wallpaper64.exe", "wallpaper32.exe"].into_iter().find_map(|exe| root.join(exe).canonicalize().ok().filter(|p| p.starts_with(&root) && p.is_file()))
        })?;
        Some(asked_with(&program, &project))
    }

    /// Has Wallpaper Engine show it, on a click of the listener's: looked for again, as it is
    /// now. Whether it was asked.
    pub fn put_on(&self) -> bool {
        self.asks(&crate::wallpaper::libraries()).is_some_and(|(program, args)| crate::procs::ask_wallpaper_engine(&program, &args).is_ok())
    }
}

/// What is run to have `project` put on by `program`, both real paths.
fn asked_with(program: &Path, project: &Path) -> (PathBuf, [std::ffi::OsString; 4]) {
    (unlong(program), ["-control".into(), "openWallpaper".into(), "-file".into(), unlong(project).into_os_string()])
}

/// A path as other programs take it: without the `\\?\` Windows gives a real path with.
fn unlong(path: &Path) -> PathBuf {
    let plain = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.as_bytes().get(1) == Some(&b':'));
    plain.map_or_else(|| path.to_owned(), PathBuf::from)
}

/// What Wallpaper Engine shows now, for a theme to go with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Now {
    /// One others can have too.
    Shared(Wall),
    /// One made here and on no Workshop: its title, for the listener alone.
    Local(String),
}

/// Whether the desktop is what is seen behind a theme over `backdrop`.
pub fn seen_behind(backdrop: crate::theme::Behind) -> bool {
    matches!(backdrop, crate::theme::Behind::Desktop | crate::theme::Behind::Glass)
}

/// What Wallpaper Engine shows behind noobify now, while it runs.
pub fn now() -> Option<Now> {
    crate::wallpaper::engine().map(|e| of_project(&e.project))
}

/// The wallpaper in the folder `project`, by where it is and what its `project.json` says.
fn of_project(project: &Path) -> Now {
    let v: Value = std::fs::File::open(project.join("project.json"))
        .and_then(|f| crate::decode::at_most(f, 1 << 20))
        .ok()
        .and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok())
        .unwrap_or_default();
    let title = v.get("title").and_then(Value::as_str).unwrap_or_default();
    // (Steam writes its paths either way round, and Windows minds no capitals.)
    let path = project.to_string_lossy().replace('\\', "/");
    let mut up = path.split('/').rev().filter(|p| !p.is_empty());
    let name = up.next().unwrap_or_default();
    let above: Vec<String> = up.take(3).map(str::to_lowercase).collect();
    let is = |folders: [&str; 3]| above == folders;
    let from = if is([APP, "content", "workshop"]) {
        workshop(name)
    } else if is(["defaultprojects", "projects", "wallpaper_engine"]) {
        stock(name)
    } else {
        // (One of the listener's own that they published says its number.)
        v.get("workshopid").and_then(Value::as_str).and_then(workshop)
    };
    from.map_or_else(|| Now::Local(title_of(title)), |from| Now::Shared(Wall::new(from, title)))
}

/// What is told of a wallpaper that can't be linked.
pub fn local_note(title: &str) -> String {
    format!("Your wallpaper won't be sent. \u{201c}{title}\u{201d} is a Wallpaper Engine project on this computer alone, and neither it nor its folder goes along: only the theme itself does. To link the wallpaper too, publish it to Steam Workshop first.")
}

/// What goes with a theme beside its look: its maker's note, and the wallpaper it is for.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Extras {
    pub note: String,
    pub wall: Option<Wall>,
}

impl Extras {
    /// As they are for a theme over `backdrop`: a wallpaper only where it is seen.
    pub fn over(self, backdrop: crate::theme::Behind) -> Self {
        Self { wall: self.wall.filter(|_| seen_behind(backdrop)), ..self }
    }

    /// Into a theme's words, those there are.
    pub fn put(&self, v: &mut Value) {
        let note = tidy_note(&self.note);
        if !note.is_empty() {
            v["note"] = note.into();
        }
        if let Some(wall) = &self.wall {
            v["wallpaper"] = wall.json();
        }
    }

    /// Out of them again. Err for a wallpaper that is no number and no plain name.
    pub fn read(v: &Value) -> Result<Self, ()> {
        let wall = v.get("wallpaper").map(|w| Wall::read(w).ok_or(())).transpose()?;
        Ok(Self { note: tidy_note(v.get("note").and_then(Value::as_str).unwrap_or_default()), wall })
    }
}

/// A note as it can be shown: one line of plain words, no tags, nothing unseen.
pub fn tidy_note(note: &str) -> String {
    tidy_line(&untagged(note), NOTE_MOST)
}

/// `words` without any tag, nor one that another was hiding, in one pass over them. (A tag that
/// never ends loses its `<` alone.)
fn untagged(words: &str) -> String {
    let (mut plain, mut rest, mut ends) = (String::with_capacity(words.len()), words, true);
    while let Some(c) = rest.chars().next() {
        // What is kept so far has no tag in it, but its last `<` may begin one with what is next.
        if plain.ends_with('<') && (c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            plain.pop();
            let end = if ends { rest.find('>') } else { None };
            ends = end.is_some();
            rest = end.map_or(rest, |end| &rest[end + 1..]);
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    plain
}

/// A wallpaper's title as it is shown.
fn title_of(said_: &str) -> String {
    Some(said(said_, TITLE_MOST)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into())
}

/// `words` tidied as a note is, and none of them an address or a path: a wallpaper's title is
/// its maker's, and "NieR:Automata" is to be no reason for a theme to be turned down.
fn said(words: &str, most: usize) -> String {
    let leads = |s: &str| crate::pack::leads_out(&Value::String(s.to_owned()));
    let words = tidy_line(&tidy_note(&words.chars().take(4 * TITLE_MOST).collect::<String>()), most);
    if !leads(&words) {
        return words;
    }
    let spaced = tidy_line(&words.replace(':', ": "), most);
    if !leads(&spaced) { spaced } else { tidy_line(&spaced.split(' ').filter(|w| !leads(w)).collect::<Vec<_>>().join(" "), most) }
}

#[cfg(test)]
#[path = "wall_tests.rs"]
mod tests;
