//! Home's "Jump back in": what the listener set out to play lately. A song played from
//! a list that was started (an album, a playlist, the liked songs, a radio, an
//! artist's page) counts towards that list, which is listed once, as itself; anything
//! else is listed as the song it is: a song started on its own, one queued by hand,
//! one the player picked when the queue ran out, one heard in a listening party.

use crate::Kind;
use crate::api::{Card, Track};
use serde::{Deserialize, Serialize};

/// The list a queue was started from, as the card that opens it again. Each song
/// queued from it carries it (`Track::from`) for as long as it is in the queue.
#[derive(Clone, Serialize, Deserialize)]
pub struct Source {
    pub kind: Kind,
    pub card: Card,
}

impl Source {
    fn same(&self, other: &Source) -> bool {
        self.kind == other.kind && self.card.id == other.card.id
    }
}

/// A song in the history the Recent tab shows, with the list it was played from, if
/// it was. Kept on disk as the song itself with the list beside its fields, so an
/// entry from before lists were noted reads as a song played on its own, and an older
/// noobify reads these as songs.
#[derive(Clone, Serialize, Deserialize)]
pub struct Heard {
    #[serde(flatten)]
    pub track: Track,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Source>,
}

impl std::ops::Deref for Heard {
    type Target = Track;
    fn deref(&self) -> &Track {
        &self.track
    }
}

/// Gives each song of a list that was started the list, so that what plays from it
/// says where it came from.
pub fn tag(tracks: &mut [Track], from: Option<Source>) {
    let from = from.map(std::sync::Arc::new);
    for t in tracks {
        t.from = from.clone();
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Album => "Album",
        Kind::Artist => "Artist",
        Kind::Radio => "Radio",
        Kind::Playlist | Kind::Liked | Kind::YtList | Kind::YtVideo => "Playlist",
    }
}

/// Strips any repeated leading `"{kind} · "` (or bare `"{kind}"`) prefix from a card
/// subtitle, so cards opened from "Jump back in" and already-stacked entries in
/// `history.json` self-heal to the plain subtitle.
pub fn strip_kind_prefix(kind: Kind, sub: &str) -> &str {
    let label = kind_label(kind);
    let mut s = sub.trim();
    loop {
        if s == label {
            return "";
        }
        let Some(rest) = s.strip_prefix(label) else {
            break;
        };
        let rest_trimmed = rest.trim_start();
        if let Some(after_dot) = rest_trimmed.strip_prefix('\u{b7}') {
            s = after_dot.trim_start();
        } else {
            break;
        }
    }
    s
}

impl Source {
    /// Builds a `Source` with any leading `"{kind} · "` prefix stripped from `card.sub`
    /// so persisted `history.json` entries never stack prefixes across open-and-play cycles.
    pub fn clean(kind: Kind, mut card: Card) -> Self {
        card.sub = strip_kind_prefix(kind, &card.sub).to_owned();
        Self { kind, card }
    }

    /// Its card in the row, saying what kind of list it is under its name ("Album ·
    /// Freddie Gibbs"), as songs and lists sit side by side there.
    pub fn shown(&self) -> Card {
        let kind = kind_label(self.kind);
        let sub = strip_kind_prefix(self.kind, &self.card.sub);
        // (An artist's name says who already; the liked songs' line is the kind.)
        let sub = if sub.is_empty() || self.kind == Kind::Artist { kind.to_owned() } else { format!("{kind} · {sub}") };
        Card { sub, by: Vec::new(), ..self.card.clone() }
    }
}

/// One entry of the row.
pub enum Entry<'a> {
    Song(&'a Track),
    List(&'a Source),
}

/// The row from the history (newest first, as it is kept; each song once, as last
/// played): each list once, where the latest song played from it puts it, and each
/// song not played from a list on its own. `song_ok` says which songs can be shown.
pub fn back<'a>(history: &'a [(u64, Heard)], most: usize, song_ok: impl Fn(&Track) -> bool) -> Vec<Entry<'a>> {
    let mut order: Vec<&(u64, Heard)> = history.iter().collect();
    // (Kept newest first already; a stable sort keeps ties as they were.)
    order.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut row: Vec<Entry> = Vec::new();
    for (_, h) in order {
        if row.len() >= most {
            break;
        }
        match &h.from {
            Some(from) if !row.iter().any(|e| matches!(e, Entry::List(l) if l.same(from))) => row.push(Entry::List(from)),
            Some(_) => {}
            None if song_ok(&h.track) => row.push(Entry::Song(&h.track)),
            None => {}
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), name: uri.into(), ..Default::default() }
    }

    fn list(kind: Kind, id: &str) -> Source {
        Source { kind, card: Card { id: id.into(), name: id.into(), ..Default::default() } }
    }

    fn heard(at: u64, uri: &str, from: Option<Source>) -> (u64, Heard) {
        (at, Heard { track: song(uri), from })
    }

    fn names(row: &[Entry]) -> Vec<String> {
        row.iter()
            .map(|e| match e {
                Entry::Song(t) => format!("song {}", t.uri),
                Entry::List(l) => format!("list {}", l.card.id),
            })
            .collect()
    }

    #[test]
    fn songs_of_a_list_make_one_entry() {
        let alfredo = || Some(list(Kind::Album, "alfredo-2"));
        let history = [heard(50, "a4", alfredo()), heard(40, "a3", alfredo()), heard(30, "single", None), heard(20, "a2", alfredo()), heard(10, "a1", alfredo())];
        assert_eq!(names(&back(&history, 20, |_| true)), ["list alfredo-2", "song single"]);
    }

    #[test]
    fn a_list_played_from_again_moves_to_the_front() {
        let history = [
            heard(60, "p1", Some(list(Kind::Playlist, "mix"))),
            heard(50, "r1", Some(list(Kind::Radio, "radio"))),
            heard(40, "solo", None),
            heard(30, "a1", Some(list(Kind::Album, "album"))),
            heard(20, "p0", Some(list(Kind::Playlist, "mix"))),
        ];
        assert_eq!(names(&back(&history, 20, |_| true)), ["list mix", "list radio", "song solo", "list album"]);
    }

    #[test]
    fn lists_of_another_kind_with_the_same_id_stay_apart() {
        let history = [heard(20, "x", Some(list(Kind::Artist, "same"))), heard(10, "y", Some(list(Kind::Radio, "same")))];
        assert_eq!(back(&history, 20, |_| true).len(), 2);
    }

    #[test]
    fn newest_first_whatever_the_order_kept_and_no_more_than_asked() {
        let history = [heard(10, "old", None), heard(30, "new", None), heard(20, "mid", Some(list(Kind::Liked, "liked")))];
        assert_eq!(names(&back(&history, 2, |_| true)), ["song new", "list liked"]);
    }

    #[test]
    fn songs_that_cannot_be_shown_are_left_out_but_their_lists_are_not() {
        let history = [heard(20, "spotify:track:1", None), heard(10, "spotify:track:2", Some(list(Kind::Album, "album")))];
        assert_eq!(names(&back(&history, 20, |t| t.uri.starts_with("youtube:"))), ["list album"]);
    }

    #[test]
    fn old_history_reads_as_songs_and_older_versions_can_read_the_new() {
        // An entry kept before lists were noted.
        let old: Vec<(u64, Heard)> = serde_json::from_str(r#"[[5, {"uri": "youtube:abc", "name": "A song"}]]"#).unwrap();
        assert!(old[0].1.from.is_none() && old[0].1.uri == "youtube:abc");
        // A new one, as an older noobify (a plain song) reads it.
        let new = vec![heard(7, "youtube:def", Some(list(Kind::Album, "album")))];
        let text = serde_json::to_string(&new).unwrap();
        let as_before: Vec<(u64, Track)> = serde_json::from_str(&text).unwrap();
        assert_eq!(as_before[0].1.uri, "youtube:def");
        let back_in: Vec<(u64, Heard)> = serde_json::from_str(&text).unwrap();
        assert_eq!(back_in[0].1.from.as_ref().map(|f| f.card.id.as_str()), Some("album"));
        // A song not from a list is kept just as before.
        assert!(!serde_json::to_string(&heard(1, "x", None)).unwrap().contains("from"));
    }

    #[test]
    fn a_list_says_what_kind_it_is() {
        let card = |sub: &str| Card { id: "x".into(), name: "Alfredo 2".into(), sub: sub.into(), ..Default::default() };
        let shown = |kind, sub: &str| Source { kind, card: card(sub) }.shown().sub;
        assert_eq!(shown(Kind::Album, "Freddie Gibbs"), "Album · Freddie Gibbs");
        assert_eq!(shown(Kind::Radio, "MF DOOM"), "Radio · MF DOOM");
        assert_eq!(shown(Kind::Liked, "Playlist"), "Playlist");
        assert_eq!(shown(Kind::Artist, ""), "Artist");
        assert_eq!(shown(Kind::YtList, ""), "Playlist");
    }

    #[test]
    fn tagging_gives_every_song_the_list() {
        let mut songs = vec![song("a"), song("b")];
        tag(&mut songs, Some(list(Kind::Playlist, "p")));
        assert!(songs.iter().all(|t| t.from.as_ref().is_some_and(|f| f.card.id == "p")));
        tag(&mut songs, None);
        assert!(songs.iter().all(|t| t.from.is_none()));
    }

    #[test]
    fn stacked_kind_prefixes_self_heal_and_stay_idempotent() {
        let card = |sub: &str| Card { id: "p1".into(), name: "rip".into(), sub: sub.into(), ..Default::default() };

        // Already-corrupted history.json entry self-heals to a single prefix.
        let stacked = Source { kind: Kind::Playlist, card: card("Playlist · Playlist · Playlist · Dev Patel") };
        assert_eq!(stacked.shown().sub, "Playlist · Dev Patel");
        assert_eq!(strip_kind_prefix(Kind::Playlist, "Playlist·Dev Patel"), "Dev Patel");
        assert_eq!(strip_kind_prefix(Kind::Playlist, "Playlist · Playlist"), "");
        assert_eq!(strip_kind_prefix(Kind::Playlist, "Playlist Curator"), "Playlist Curator");

        // Repeated open-from-Jump-Back-In-and-play cycles stay strictly idempotent.
        for (kind, raw, expected_shown) in [
            (Kind::Playlist, "Dev Patel", "Playlist · Dev Patel"),
            (Kind::Album, "Freddie Gibbs", "Album · Freddie Gibbs"),
            (Kind::Radio, "MF DOOM", "Radio · MF DOOM"),
        ] {
            let mut src = Source::clean(kind, card(raw));
            assert_eq!(src.card.sub, raw);
            for _ in 0..8 {
                let shown = src.shown();
                assert_eq!(shown.sub, expected_shown);
                // Even if a caller passes the shown card directly without clean(), shown() stays idempotent.
                let uncleaned = Source { kind, card: shown.clone() };
                assert_eq!(uncleaned.shown().sub, expected_shown);
                src = Source::clean(kind, shown);
                assert_eq!(src.card.sub, raw);
            }
        }

        // Plain kind label, empty sub, and Artist behavior remain unchanged.
        assert_eq!(Source { kind: Kind::Playlist, card: card("Playlist") }.shown().sub, "Playlist");
        assert_eq!(Source { kind: Kind::Playlist, card: card("") }.shown().sub, "Playlist");
        assert_eq!(Source { kind: Kind::Artist, card: card("Artist · Someone") }.shown().sub, "Artist");
        assert_eq!(Source { kind: Kind::Artist, card: card("") }.shown().sub, "Artist");
    }
}
