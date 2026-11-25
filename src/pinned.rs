//! What is pinned in Your Library: playlists (made here, Spotify's, SoundCloud's),
//! albums and artists the listener wants at the top. Liked Songs is always first and
//! is never one of them. The pins come first in the order they were put in (or dragged
//! to), then everything else in its usual order; a tab of one kind shows that kind's
//! pins first, in the same order among themselves.
//!
//! Each is kept by its kind and id, never its place in a list, so a pin holds while
//! what it pins isn't there just now (Spotify offline, the library still loading): it
//! comes back in its place when that does.

use crate::config;
use crate::store::Store;

/// The kind of thing pinned, as the library's tabs part them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shelf {
    Playlist,
    Album,
    Artist,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Pin {
    pub kind: Shelf,
    pub id: String,
}

impl Pin {
    pub fn new(kind: Shelf, id: &str) -> Self {
        Self { kind, id: id.to_owned() }
    }
}

/// Where a pin is dropped among the others: just before or just after this one.
#[derive(Clone, PartialEq, Debug)]
pub enum Spot {
    Before(Pin),
    After(Pin),
}

fn file() -> std::path::PathBuf {
    config::dir().join("pinned.json")
}

/// The pins, first to last.
static PINS: Store<Vec<Pin>> = Store::new(file, "your pinned library");

pub fn all() -> Vec<Pin> {
    PINS.read(Vec::clone)
}

/// Pins (at the end of the pins) or unpins.
pub fn set(pin: &Pin, on: bool) {
    PINS.edit_if(|pins| ((), toggle(pins, pin, on)));
}

/// Moves a pin to `to`, pinning it if it wasn't.
pub fn place(pin: &Pin, to: &Spot) {
    PINS.edit_if(|pins| ((), moved(pins, pin, to)));
}

/// Lets go of the pins of playlists made here that are gone. (Not when one is
/// deleted: undoing that brings its pin back too. Spotify's and the rest stay
/// pinned while they can't be seen.)
pub fn tidy() {
    let own = crate::library::own_ids();
    PINS.edit_if(|pins| {
        let before = pins.len();
        pins.retain(|p| !crate::library::is_own(&p.id) || own.contains(&p.id));
        ((), pins.len() != before)
    });
}

fn toggle(pins: &mut Vec<Pin>, pin: &Pin, on: bool) -> bool {
    let had = pins.contains(pin);
    if on && !had {
        pins.push(pin.clone());
    } else if !on && had {
        pins.retain(|p| p != pin);
    }
    on != had
}

fn moved(pins: &mut Vec<Pin>, pin: &Pin, to: &Spot) -> bool {
    let (next, after) = match to {
        Spot::Before(p) => (p, false),
        Spot::After(p) => (p, true),
    };
    if next == pin {
        return false;
    }
    let before = pins.clone();
    pins.retain(|p| p != pin);
    let at = match pins.iter().position(|p| p == next) {
        Some(i) => i + after as usize,
        None => pins.len(),
    };
    pins.insert(at, pin.clone());
    *pins != before
}

/// `items` with the pinned ones first, in the pins' order, then the rest as they
/// came; and how many are pinned. `key` says what each one is.
pub fn ordered<T>(pins: &[Pin], items: Vec<T>, key: impl Fn(&T) -> Pin) -> (Vec<T>, usize) {
    let rank: std::collections::HashMap<&Pin, usize> = pins.iter().enumerate().map(|(i, p)| (p, i)).collect();
    let (mut first, rest): (Vec<(usize, T)>, Vec<(usize, T)>) = items.into_iter().map(|t| (rank.get(&key(&t)).copied().unwrap_or(usize::MAX), t)).partition(|(r, _)| *r != usize::MAX);
    first.sort_by_key(|(r, _)| *r);
    let n = first.len();
    (first.into_iter().chain(rest).map(|(_, t)| t).collect(), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(id: &str) -> Pin {
        Pin::new(Shelf::Playlist, id)
    }
    fn al(id: &str) -> Pin {
        Pin::new(Shelf::Album, id)
    }
    fn ar(id: &str) -> Pin {
        Pin::new(Shelf::Artist, id)
    }

    /// The library as the sidebar lists it: playlists, then albums, then artists.
    fn library() -> Vec<Pin> {
        vec![pl("p1"), pl("p2"), pl("p3"), al("a1"), al("a2"), ar("r1"), ar("r2")]
    }

    fn names(items: &[Pin]) -> Vec<&str> {
        items.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn all_shows_the_pins_first_in_their_order_then_the_rest() {
        let pins = [ar("r2"), pl("p3"), al("a1")];
        let (all, n) = ordered(&pins, library(), Clone::clone);
        assert_eq!(names(&all), ["r2", "p3", "a1", "p1", "p2", "a2", "r1"]);
        assert_eq!(n, 3);
        // Nothing pinned, nothing moves.
        assert_eq!(ordered(&[], library(), Clone::clone), (library(), 0));
    }

    #[test]
    fn a_tab_of_one_kind_shows_its_pins_first_in_the_same_order() {
        let pins = [pl("p3"), al("a2"), pl("p1"), ar("r2")];
        let tab = |kind: Shelf| ordered(&pins, library().into_iter().filter(|p| p.kind == kind).collect(), Clone::clone);
        let (playlists, n) = tab(Shelf::Playlist);
        assert_eq!((names(&playlists), n), (vec!["p3", "p1", "p2"], 2));
        let (albums, n) = tab(Shelf::Album);
        assert_eq!((names(&albums), n), (vec!["a2", "a1"], 1));
        let (artists, n) = tab(Shelf::Artist);
        assert_eq!((names(&artists), n), (vec!["r2", "r1"], 1));
    }

    #[test]
    fn the_same_id_of_another_kind_is_not_pinned() {
        let (all, n) = ordered(&[al("p2")], library(), Clone::clone);
        assert_eq!((names(&all), n), (names(&library()), 0));
    }

    #[test]
    fn pins_of_what_is_not_there_are_kept_and_come_back_in_their_place() {
        let mut pins = vec![pl("spotify-offline"), al("a2"), pl("p1")];
        // Spotify's playlist isn't loaded: the others are pinned as if it weren't there.
        let (all, n) = ordered(&pins, library(), Clone::clone);
        assert_eq!((&names(&all)[..2], n), (&["a2", "p1"][..], 2));
        // Moving the others around keeps it.
        assert!(moved(&mut pins, &pl("p1"), &Spot::Before(al("a2"))));
        assert!(toggle(&mut pins, &ar("r1"), true));
        assert_eq!(pins, [pl("spotify-offline"), pl("p1"), al("a2"), ar("r1")]);
        // And once it's back it leads, as it was put.
        let mut back = library();
        back.push(pl("spotify-offline"));
        let (all, _) = ordered(&pins, back, Clone::clone);
        assert_eq!(names(&all)[..4], ["spotify-offline", "p1", "a2", "r1"]);
    }

    #[test]
    fn pins_are_dragged_into_place_and_an_unpinned_one_dropped_among_them_is_pinned() {
        let mut pins = vec![pl("p1"), pl("p2"), al("a1")];
        assert!(moved(&mut pins, &al("a1"), &Spot::Before(pl("p1"))));
        assert_eq!(pins, [al("a1"), pl("p1"), pl("p2")]);
        assert!(moved(&mut pins, &al("a1"), &Spot::After(pl("p2"))));
        assert_eq!(pins, [pl("p1"), pl("p2"), al("a1")]);
        // Dropped where it already is, or on itself, nothing changes.
        assert!(!moved(&mut pins, &pl("p2"), &Spot::After(pl("p1"))));
        assert!(!moved(&mut pins, &pl("p2"), &Spot::Before(pl("p2"))));
        // One not pinned, dropped among them, is pinned there.
        assert!(moved(&mut pins, &ar("r1"), &Spot::Before(pl("p2"))));
        assert_eq!(pins, [pl("p1"), ar("r1"), pl("p2"), al("a1")]);
        // In the Playlists tab only p1 and p2 are seen: dropping p1 after p2 leaves
        // the artist and album where they were among the rest.
        assert!(moved(&mut pins, &pl("p1"), &Spot::After(pl("p2"))));
        assert_eq!(pins, [ar("r1"), pl("p2"), pl("p1"), al("a1")]);
        // Pinning twice keeps one; unpinning takes it out.
        assert!(!toggle(&mut pins, &pl("p1"), true));
        assert!(toggle(&mut pins, &pl("p1"), false));
        assert!(!toggle(&mut pins, &pl("p1"), false));
        assert_eq!(pins, [ar("r1"), pl("p2"), al("a1")]);
    }

    #[test]
    fn pins_are_kept_on_disk_and_read_back_the_same() {
        fn file() -> std::path::PathBuf {
            std::env::temp_dir().join(format!("noobify-test-pinned-{}", std::process::id())).join("pinned.json")
        }
        static WRITTEN: Store<Vec<Pin>> = Store::new(file, "the pinned test file");
        static READ: Store<Vec<Pin>> = Store::new(file, "the pinned test file");
        let _ = std::fs::remove_file(file());
        WRITTEN.edit_if(|pins| ((), toggle(pins, &pl("spotify:37i9dQZF1DXcBWIGoYBM5M"), true)));
        WRITTEN.edit_if(|pins| ((), toggle(pins, &ar("4Z8W4fKeB5YxbusRsdQVPb"), true)));
        WRITTEN.edit_if(|pins| ((), moved(pins, &al("1DFixLWuPkv3KT3TnV35m3"), &Spot::Before(ar("4Z8W4fKeB5YxbusRsdQVPb")))));
        let written = WRITTEN.read(Vec::clone);
        assert_eq!(READ.read(Vec::clone), written);
        assert_eq!(written.len(), 3);
        // Kept by kind and id, plainly.
        let text = String::from_utf8(std::fs::read(file()).unwrap()).unwrap();
        assert!(text.contains(r#"{"kind":"album","id":"1DFixLWuPkv3KT3TnV35m3"}"#), "{text}");
        let _ = std::fs::remove_dir_all(file().parent().unwrap());
    }
}
