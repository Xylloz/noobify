//! The top bar's search: everything asked at once (YouTube, SoundCloud, Spotify or the
//! open catalogue), and what each says put together into one list of songs, the
//! records first. The search page shows it; "Choose a version" asks it the same way
//! for the song it is choosing for (see `versions`).

use crate::api::{Card, SearchResults, Track};
use crate::{catalog, lyrics, youtube};
use std::sync::Arc;

/// Where a search's answers come from. `Web` asks the real ones; the tests' stand-ins
/// count what is asked.
pub trait Sources: Send + Sync {
    /// YouTube's songs for the words.
    fn youtube(&self, query: &str) -> Vec<Track>;
    /// SoundCloud's tracks for the words that play without a subscription.
    fn soundcloud(&self, query: &str) -> Vec<Track>;
    /// The open catalogue's songs, albums and artists.
    fn catalogue(&self, query: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>);
    /// Spotify's answer; `None` when no account is signed in.
    fn spotify(&self, query: &str) -> Option<Result<SearchResults, String>>;
    /// A Spotify album's songs.
    fn spotify_album(&self, id: &str) -> Option<Vec<Track>>;
    /// A catalogue album's songs, the most played first.
    fn catalogue_album(&self, id: &str) -> Vec<Track>;
}

/// The real sources, Spotify through this account (when there is one).
pub struct Web(pub Option<crate::api::Api>);

impl Sources for Web {
    fn youtube(&self, query: &str) -> Vec<Track> {
        youtube::search_songs(query)
    }
    fn soundcloud(&self, query: &str) -> Vec<Track> {
        youtube::sound_playable(youtube::sound_search(query, 20).into_iter().map(|(t, _)| t).collect())
    }
    fn catalogue(&self, query: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
        catalog::search(query)
    }
    fn spotify(&self, query: &str) -> Option<Result<SearchResults, String>> {
        self.0.as_ref().filter(|a| a.connected()).map(|a| a.search(query))
    }
    fn spotify_album(&self, id: &str) -> Option<Vec<Track>> {
        self.0.as_ref()?.album(id).ok().map(|a| a.tracks)
    }
    fn catalogue_album(&self, id: &str) -> Vec<Track> {
        catalog::album_songs(id)
    }
}

/// A search's songs, and what else came with them for the page.
#[derive(Default)]
pub struct Songs {
    /// In the order shown (see `order`).
    pub tracks: Vec<Track>,
    /// How many records lead.
    pub lead: usize,
    pub from_spotify: usize,
    pub from_youtube: usize,
    /// The records are the open catalogue's (no Spotify, or Spotify would not answer).
    pub from_catalogue: bool,
    /// The album the search names, with its songs.
    pub meant: Option<(Card, Vec<Track>)>,
    /// Spotify's whole answer, when it gave one.
    pub spotify: Option<SearchResults>,
    /// The catalogue's albums and artists.
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    /// The artist the search names, from the answers so far (see `meant_artist`;
    /// SoundCloud's, which come later, are looked at once they do).
    pub artist: Option<Meant>,
}

/// Searches everywhere at once for `q`; YouTube only with `youtube` (nothing at all
/// is asked of it otherwise). Gives the songs as soon as all but SoundCloud have
/// answered, and SoundCloud's still on their way: its search takes 3 to 5 seconds,
/// and finding which of its songs anyone may play about 4 more.
pub fn songs(src: Arc<dyn Sources>, q: &str, youtube: bool) -> Result<(Songs, crate::pool::Handle<Vec<Track>>), String> {
    // The records themselves lead (they know their album and artist), then YouTube's uploads.
    let ask = |f: fn(&dyn Sources, &str) -> Vec<Track>| {
        let (src, q) = (src.clone(), q.to_owned());
        crate::pool::spawn(move || f(&*src, &q))
    };
    let videos = youtube.then(|| ask(|s, q| s.youtube(q)));
    let sounds = ask(|s, q| s.soundcloud(q));
    // The open catalogue says which records there are: without Spotify, and when
    // Spotify will not answer (it limits how often its search may be asked), so the
    // records still lead and not whatever upload YouTube puts first.
    let records = {
        let (src, q) = (src.clone(), q.to_owned());
        crate::pool::spawn(move || src.catalogue(&q))
    };
    let spotify = src.spotify(q);
    let from_catalogue = !matches!(spotify, Some(Ok(_)));
    // (The catalogue's albums are kept either way: they say which album a search
    // names, however it is typed.)
    let (records, albums, artists) = records.join().unwrap_or_default();
    let records = if from_catalogue { records } else { Vec::new() };
    let mut tracks = videos.map(|v| v.join().unwrap_or_default()).unwrap_or_default();
    let found = match spotify {
        Some(Ok(found)) => Some(found),
        Some(Err(e)) if tracks.is_empty() && records.is_empty() => return Err(e),
        _ => None,
    };
    let from_spotify = found.as_ref().map_or(0, |f| f.tracks.len());
    // A search that names an album ("iceman", "drake icemans") is answered with its
    // songs too, the most played first, two for each other song, and the album itself
    // leads the page.
    let spotify_albums = found.as_ref().map(|f| f.albums.as_slice()).unwrap_or_default();
    let meant = match catalog::meant_album(q, spotify_albums) {
        Some(a) => src.spotify_album(&a.id).map(|songs| (a.clone(), songs)),
        None => catalog::meant_album(q, &albums).map(|a| (a.clone(), src.catalogue_album(&a.id))),
    };
    // (A single named like the search is the song itself, not an album.)
    let meant = meant.filter(|(_, songs)| songs.len() >= 4);
    let others: Vec<Track> = found.iter().flat_map(|f| f.tracks.iter().cloned()).chain(records).collect();
    let mixed: Vec<Track> = match &meant {
        Some((_, songs)) => {
            let (mut a, mut b) = (songs.iter().take(10).cloned(), others.into_iter());
            let mut mixed = Vec::new();
            loop {
                let before = mixed.len();
                mixed.extend(a.next().into_iter().chain(a.next()).chain(b.next()));
                if mixed.len() == before {
                    break mixed;
                }
            }
        }
        None => others,
    };
    let mut known: Vec<Track> = Vec::new();
    // A song is often listed once per album, single and deluxe edition it is on: the
    // first of those alike stands for them all.
    for t in mixed {
        let alike = |k: &Track| lyrics::norm(&k.name) == lyrics::norm(&t.name) && crate::lead_artist(k) == crate::lead_artist(&t) && k.duration_ms.abs_diff(t.duration_ms) <= 2000;
        if !known.iter().any(alike) {
            known.push(t);
        }
    }
    // And an upload that is one of those very recordings, with no picture of its own,
    // is that song a second time.
    tracks.retain(|t| !known.iter().any(|k| youtube::same_recording(k, t)));
    let from_youtube = tracks.len();
    // (Naming an album, its songs lead: up to 15 records before YouTube's.)
    let (tracks, lead) = order(known, tracks, if meant.is_some() { 15 } else { 5 });
    // The artist the search names: from what has been answered already, never a
    // further request (so nothing more is asked while a service limits noobify).
    let spotify_artists = found.as_ref().map(|f| f.artists.as_slice()).unwrap_or_default();
    let artist = meant_artist(q, spotify_artists, &artists, &tracks).map(with_face);
    let songs = Songs { tracks, lead, from_spotify, from_youtube, from_catalogue, meant, spotify: found, albums, artists, artist };
    Ok((songs, sounds))
}

/// What an offline search shows (see `net`): of the songs on this PC and in the kept
/// library (`here`), one of each, those with every word of `q` in their title, artist
/// or album; those whose title or artist holds the whole of `q` first.
pub fn on_this_pc(q: &str, here: Vec<Track>) -> Vec<Track> {
    let q = q.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    let (mut whole, mut rest) = (Vec::new(), Vec::new());
    for t in here {
        let (name, by) = (t.name.to_lowercase(), t.artists.to_lowercase());
        let all = format!("{name} {by} {}", t.album.to_lowercase());
        if t.unloaded() || !words.iter().all(|w| all.contains(w)) || !seen.insert(t.uri.clone()) || !seen.insert(format!("{name}\u{1}{by}")) {
            continue;
        }
        if name.contains(&q) || by.contains(&q) { whole.push(t) } else { rest.push(t) }
    }
    whole.into_iter().chain(rest).take(200).collect()
}

/// A search's songs in the order shown: the records lead (five of them), then the
/// uploads, then the rest of the records. Except that YouTube's own first answer
/// leads when it names a song none of those five records is: YouTube is nearly always
/// right about which song is meant, and the catalogue can lack it altogether (it has
/// no "Money Trees" by Kendrick Lamar, only covers). Also how many records lead.
pub fn order(mut known: Vec<Track>, mut uploads: Vec<Track>, lead: usize) -> (Vec<Track>, usize) {
    let rest = known.split_off(known.len().min(lead));
    let first = uploads.first().map(|t| {
        let (artist, title, sure) = lyrics::wanted(t);
        let (artist, title) = (lyrics::norm(&artist), lyrics::norm(&title));
        let missing = !known.iter().any(|k| {
            let (by, name) = (lyrics::norm(&k.artists), lyrics::norm(&k.name));
            (by.contains(&artist) || artist.contains(&by)) && (name.contains(&title) || title.contains(&name))
        });
        sure && !artist.is_empty() && missing
    });
    let lead = known.len();
    let mut out: Vec<Track> = Vec::new();
    if first == Some(true) {
        out.push(uploads.remove(0));
    }
    out.extend(known);
    out.extend(uploads);
    out.extend(rest);
    (out, lead)
}

/// The artist a search names, and how closely.
#[derive(Clone)]
pub struct Meant {
    /// Their card: `id` is their Spotify or catalogue id (their artist page), or the
    /// link of their YouTube channel or SoundCloud profile when only those know them
    /// (`main::nav_for` opens `Nav::Channel` for that, which is still their artist
    /// page when Spotify or the catalogue turn out to know them). `sub` is empty, or
    /// the service they are known on.
    pub card: Card,
    /// Spelled as the search is (letter case, accents and the like aside), not just
    /// close to it or the start of it.
    pub exact: bool,
    /// Spotify or the catalogue know them (not only an uploads service).
    pub on_record: bool,
}

/// Search words that say what kind of thing is wanted, not whose: a search of only
/// these names nobody.
const NOISE: [&str; 24] = [
    "official", "video", "music", "lyrics", "lyric", "audio", "remix", "mix", "live", "cover", "feat", "ft", "the", "a", "an", "hd", "full", "album", "song", "songs", "instrumental", "karaoke", "slowed", "reverb",
];

/// A name as names are compared: letter case, accents, full-width letters, spaces and
/// punctuation aside; "$" and a "!" between letters read as the letters they stand
/// for (A$AP, P!nk); a leading "The" left out (The Weeknd is "weeknd"); and what a
/// YouTube channel adds to its artist's name ("DrakeVEVO", "Drake - Topic") taken off.
pub fn name_key(name: &str) -> String {
    let words = name_words(name);
    let skip = usize::from(words.len() > 1 && words[0] == "the");
    words[skip..].concat()
}

/// `name` in words as `name_key` reads them (before "The" is left out).
fn name_words(name: &str) -> Vec<String> {
    // Full-width letters and digits (as Japanese text has them) are the plain ones.
    let wide: String = channel_name(name)
        .chars()
        .map(|c| match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            0x3000 => ' ',
            _ => c,
        })
        .collect();
    let chars: Vec<char> = channel_name(&wide).to_lowercase().chars().collect();
    let letter = |k: Option<&char>| k.is_some_and(|k| k.is_alphabetic());
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '$' => out.push('s'),
            '!' if i > 0 && letter(chars.get(i - 1)) && letter(chars.get(i + 1)) => out.push('i'),
            c if c.is_alphanumeric() => out.push_str(&unaccented(c)),
            c if c.is_whitespace() => out.push(' '),
            // Punctuation inside a word joins it (N.E.R.D, AC/DC, will.i.am); between
            // words there are spaces anyway ("Tyler, The Creator").
            _ => {}
        }
    }
    out.split_whitespace().map(str::to_owned).collect()
}

/// A YouTube channel's name as its artist's: "DrakeVEVO" and "Drake - Topic" are Drake.
pub fn channel_name(name: &str) -> &str {
    let name = name.trim();
    let cut = |suffix: &str| {
        let at = name.len().checked_sub(suffix.len())?;
        (at > 0 && name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(suffix)).then(|| name[..at].trim_end())
    };
    cut(" - Topic").or_else(|| cut("VEVO")).filter(|n| !n.is_empty()).unwrap_or(name)
}

/// A Latin letter without its accent ("é" is "e", "ø" is "o", "ß" is "ss"); any other
/// letter or digit as it is (Hangul, kana and the rest have none to take off).
fn unaccented(c: char) -> String {
    const FROM: [(&str, &str); 22] = [
        ("àáâãäåāăą", "a"),
        ("çćĉċč", "c"),
        ("ďđ", "d"),
        ("èéêëēĕėęě", "e"),
        ("ĝğġģ", "g"),
        ("ĥħ", "h"),
        ("ìíîïĩīĭįı", "i"),
        ("ĵ", "j"),
        ("ķ", "k"),
        ("ĺļľŀł", "l"),
        ("ñńņňŉ", "n"),
        ("òóôõöøōŏő", "o"),
        ("ŕŗř", "r"),
        ("śŝşš", "s"),
        ("ţťŧ", "t"),
        ("ùúûüũūŭůűų", "u"),
        ("ŵ", "w"),
        ("ýÿŷ", "y"),
        ("źżž", "z"),
        ("æ", "ae"),
        ("œ", "oe"),
        ("ß", "ss"),
    ];
    FROM.iter().find(|(set, _)| set.contains(c)).map_or_else(|| c.to_string(), |(_, to)| (*to).to_owned())
}

/// Where a name the search may mean came from, the surest first: a record service's
/// artist has their own page; an uploader is known by their channel.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Said {
    Spotify,
    Catalogue,
    YouTube,
    SoundCloud,
}

/// The artist the search names, when it names one: the best of every answer's
/// artists (Spotify's and the catalogue's own, and whoever put up YouTube's and
/// SoundCloud's uploads), one card for one name however many services know them.
///
/// The whole search must be their name, so "drake one dance" (a song) and "drake
/// iceman" (an album, see `catalog::meant_album`) name nobody. Their name:
/// - spelled the same (see `name_key`), however short, but more than one letter;
/// - or a slip of the keys from it ("draek", "kendrik lamar"), for searches of four
///   letters or more, as much as `catalog::near` allows album titles;
/// - or the start of it in whole words ("kanye" for Kanye West), only for the artist
///   Spotify or the catalogue put first in its answer, and five letters or more: a
///   record service knows who a first name means, an uploader's name may be anything.
///
/// Spelled the same from a record service beats everything lower down, and a slip from a
/// record service's first answer (sexy redd for Sexyy Red) beats an uploader spelled the
/// same. But the start of the name of a record service's first answer beats a name spelled
/// the same that it (or an uploader) answered lower: "kanye" is Kanye West, not an artist called Kanye.
/// Nicknames the services don't answer with, and a name in another script than they
/// spell it in ("방탄소년단" for BTS), aren't matched.
pub fn meant_artist(q: &str, spotify: &[Card], catalogue: &[Card], uploads: &[Track]) -> Option<Meant> {
    let q = q.trim();
    if q.contains("://") || q.starts_with("spotify:") || q.starts_with("www.") {
        return None;
    }
    let words = name_words(q);
    if words.iter().all(|w| NOISE.contains(&w.as_str())) {
        return None;
    }
    let want = name_key(q);
    let length = want.chars().count();
    if length < 2 {
        return None;
    }
    // Everyone the answers name: (from where, their place there, card).
    let mut named: Vec<(Said, usize, Card)> = Vec::new();
    for (said, cards) in [(Said::Spotify, spotify), (Said::Catalogue, catalogue)] {
        named.extend(cards.iter().enumerate().map(|(i, c)| (said, i, Card { id: c.id.clone(), name: c.name.clone(), art: c.art.clone(), ..Default::default() })));
    }
    for (i, t) in uploads.iter().enumerate() {
        let said = if youtube::is_sound(&t.uri) { Said::SoundCloud } else if youtube::is_video(&t.uri) { Said::YouTube } else { continue };
        // Whoever put it up: its artist when that is the uploader (see `channel_of`),
        // or the uploader named apart from the record it carries.
        let (name, link) = match youtube::channel_of(t) {
            Some(link) => (t.artists.clone(), link),
            None if !t.uploader.is_empty() => (t.uploader.clone(), t.channel.clone()),
            None => continue,
        };
        if !link.starts_with("https://") {
            continue;
        }
        let sub = if said == Said::SoundCloud { "SoundCloud" } else { "YouTube" };
        named.push((said, i, Card { id: link, name: channel_name(&name).to_owned(), sub: sub.into(), ..Default::default() }));
    }
    // How surely each is meant, the surest first:
    // 0 spelled the same, and a record service's first answer;
    // 1 the start of the name of a record service's first answer: the service put the
    //   artist people mean by it first ("kanye" for Kanye West), above a lesser-known
    //   artist who happens to be called just that, which it answers lower down;
    // 2 spelled the same, from a record service (not its first answer);
    // 3 a slip of the keys from a record service's first answer: the service ranks by
    //   who people mean, so "sexy redd" is Sexyy Red, above an uploader who happens to
    //   be called just "Sexy Redd" (no records, no picture);
    // 4 spelled the same, from an uploader only;
    // 5 a slip of the keys, anywhere else.
    let close = |said: Said, at: usize, name: &str| -> Option<u8> {
        let key = name_key(name);
        if key.is_empty() {
            return None;
        }
        let first = at == 0 && matches!(said, Said::Spotify | Said::Catalogue);
        if key == want {
            return Some(if first { 0 } else if matches!(said, Said::Spotify | Said::Catalogue) { 2 } else { 4 });
        }
        let theirs = name_words(name);
        if first && length >= 5 && words.len() < theirs.len() && theirs.starts_with(&words) {
            return Some(1);
        }
        (length >= 4 && catalog::near(&want, &key)).then_some(if first { 3 } else { 5 })
    };
    let (how, best) = named.iter().filter_map(|n| Some(((close(n.0, n.1, &n.2.name)?, n.0, n.1), n))).min_by_key(|(how, _)| *how)?;
    // One card for one name: the surest service's (their page there), with the first
    // picture any of them gives.
    let key = name_key(&best.2.name);
    let mut same: Vec<&(Said, usize, Card)> = named.iter().filter(|n| name_key(&n.2.name) == key).collect();
    same.sort_by_key(|n| (n.0, n.1));
    let mut card = same[0].2.clone();
    card.art = card.art.or_else(|| same.iter().find_map(|n| n.2.art.clone()));
    Some(Meant { card, exact: matches!(how.0, 0 | 2 | 4), on_record: matches!(same[0].0, Said::Spotify | Said::Catalogue) })
}

/// The artist's picture when no answer that named them had one: one seen already
/// (the Stats page's, or their channel's, see `youtube::channel_face`), never asked
/// for. Without one the card shows their initial.
fn with_face(mut m: Meant) -> Meant {
    if m.card.art.is_none() {
        m.card.art = crate::stats::known_face(&m.card.name).or_else(|| youtube::channel_face(&m.card.id));
    }
    m
}

/// The artist SoundCloud's uploads name, once they come, for a search the other
/// answers named nobody in (see `meant_artist`).
pub fn meant_on_soundcloud(q: &str, sounds: &[Track]) -> Option<Meant> {
    meant_artist(q, &[], &[], sounds).map(with_face)
}

/// Whether `q` is the album's title spelled the same (with or without its artist's
/// name), not only close to it.
pub fn album_exact(q: &str, album: &Card) -> bool {
    let q = lyrics::norm(q);
    let (title, by) = (lyrics::norm(&album.name), lyrics::norm(album.sub.split([',', '&']).next().unwrap_or_default()));
    !title.is_empty() && (q == title || q == format!("{by}{title}") || q == format!("{title}{by}"))
}

/// The search's top cards, the album and the artist it names: side by side when it
/// names both, the artist first only when the search is their name spelled the same
/// and only close to the album's title. Beside an album, only an artist spelled the
/// same whom Spotify or the catalogue know is shown: one slip of the keys doesn't
/// stand for two things ("icemans" is the album ICEMAN, not also an artist called
/// Iceman), and uploaders often name themselves after a record (a SoundCloud
/// "ICEMANS"), which an album a record service knows by that name outweighs.
/// `true` marks the artist.
pub fn top_cards(q: &str, album: Option<&Card>, artist: Option<&Meant>) -> Vec<(bool, Card)> {
    let mut cards: Vec<(bool, Card)> = album.map(|a| (false, a.clone())).into_iter().collect();
    if let Some(m) = artist.filter(|m| (m.exact && m.on_record) || album.is_none()) {
        let first = album.is_some_and(|a| !album_exact(q, a));
        cards.insert(if first { 0 } else { cards.len() }, (true, m.card.clone()));
    }
    cards
}

/// The line under a search's title: where its songs come from, the album or artist it
/// names first. "Songs by <artist>" only when most of the records leading are theirs.
pub fn subtitle(found: &Songs, artist: Option<&Card>) -> String {
    let (lead, from_youtube) = (found.lead, found.from_youtube);
    let then = if from_youtube > 0 { format!(", then {from_youtube} from YouTube") } else { String::new() };
    if let Some((a, _)) = &found.meant {
        return format!("Songs from the album {} by {}{then}", a.name, a.sub);
    }
    if let Some(who) = artist {
        let key = name_key(&who.name);
        let theirs = found.tracks.iter().take(lead).filter(|t| t.artists.split(", ").any(|n| name_key(n) == key)).count();
        if lead > 0 && theirs * 2 >= lead {
            return format!("Songs by {}{then}", who.name);
        }
    }
    if !found.from_catalogue {
        format!("{} from Spotify, {from_youtube} from YouTube", found.from_spotify)
    } else if lead > 0 {
        format!("{lead} records{then}")
    } else {
        format!("{from_youtube} from YouTube")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn offline_search_finds_songs_here_by_every_word() {
        let t = |uri: &str, name: &str, by: &str| Track { uri: uri.into(), name: name.into(), artists: by.into(), ..Default::default() };
        let here = vec![
            t("local:1", "Flashing Lights", "Kanye West"),
            t("youtube:a", "Stronger", "Kanye West"),
            t("youtube:b", "Stronger", "Kanye West"),
            t("local:2", "Kanye", "The Chainsmokers"),
            t("local:3", "Runaway", "Kanye West"),
            t("local:4", "Something Else", "Nobody"),
        ];
        let names = |q: &str| on_this_pc(q, here.clone()).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names("kanye"), ["Flashing Lights", "Stronger", "Kanye", "Runaway"]);
        assert_eq!(names("west runaway"), ["Runaway"]);
        assert_eq!(names("stronger"), ["Stronger"]);
        assert!(names("  ").is_empty());
    }

    /// Canned answers, and what was asked of each.
    #[derive(Default)]
    pub(crate) struct Canned {
        pub youtube: Vec<Track>,
        pub soundcloud: Vec<Track>,
        pub catalogue: Vec<Track>,
        pub spotify: Option<Vec<Track>>,
        pub spotify_artists: Vec<Card>,
        pub catalogue_artists: Vec<Card>,
        pub asked: Mutex<Vec<(&'static str, String)>>,
    }

    impl Canned {
        pub(crate) fn asked_of(&self, service: &str) -> Vec<String> {
            self.asked.lock().unwrap().iter().filter(|(s, _)| *s == service).map(|(_, q)| q.clone()).collect()
        }
        fn note(&self, service: &'static str, q: &str) {
            self.asked.lock().unwrap().push((service, q.to_owned()));
        }
    }

    impl Sources for Canned {
        fn youtube(&self, q: &str) -> Vec<Track> {
            self.note("YouTube", q);
            self.youtube.clone()
        }
        fn soundcloud(&self, q: &str) -> Vec<Track> {
            self.note("SoundCloud", q);
            self.soundcloud.clone()
        }
        fn catalogue(&self, q: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
            self.note("catalogue", q);
            (self.catalogue.clone(), Vec::new(), self.catalogue_artists.clone())
        }
        fn spotify(&self, q: &str) -> Option<Result<SearchResults, String>> {
            let tracks = self.spotify.clone()?;
            self.note("Spotify", q);
            Some(Ok(SearchResults { tracks, artists: self.spotify_artists.clone(), ..Default::default() }))
        }
        fn spotify_album(&self, _: &str) -> Option<Vec<Track>> {
            None
        }
        fn catalogue_album(&self, _: &str) -> Vec<Track> {
            Vec::new()
        }
    }

    pub(crate) fn song(uri: &str, artist: &str, name: &str, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn records_lead_then_uploads_and_editions_of_one_song_count_once() {
        let src = Arc::new(Canned {
            catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180), song("deezer:2", "Vela", "Low Tide", 181), song("deezer:3", "Vela", "High Tide", 200)],
            youtube: vec![song("youtube:aaaaaaaaaaa", "Vela - Topic", "Low Tide (Live)", 240)],
            ..Default::default()
        });
        let (found, sounds) = songs(src.clone(), "vela low tide", true).unwrap();
        let uris: Vec<&str> = found.tracks.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris, ["deezer:1", "deezer:3", "youtube:aaaaaaaaaaa"]);
        assert!(found.from_catalogue);
        assert_eq!((found.lead, found.from_youtube), (2, 1));
        assert!(sounds.join().unwrap().is_empty());
        assert_eq!(src.asked_of("YouTube"), ["vela low tide"]);
    }

    #[test]
    fn without_youtube_nothing_is_asked_of_it() {
        let src = Arc::new(Canned { youtube: vec![song("youtube:aaaaaaaaaaa", "Vela", "Low Tide", 180)], catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs(src.clone(), "vela low tide", false).unwrap();
        assert!(src.asked_of("YouTube").is_empty());
        assert_eq!(found.from_youtube, 0);
        assert!(found.tracks.iter().all(|t| !youtube::is_video(&t.uri)));
        assert_eq!(src.asked_of("catalogue"), ["vela low tide"]);
    }

    #[test]
    fn spotifys_records_stand_in_for_the_catalogues() {
        let src = Arc::new(Canned { spotify: Some(vec![song("spotify:track:1", "Vela", "Low Tide", 180)]), catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs(src, "vela low tide", true).unwrap();
        assert!(!found.from_catalogue);
        assert_eq!(found.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["spotify:track:1"]);
    }

    fn artist(name: &str) -> Card {
        Card { id: format!("id-{}", name_key(name)), name: name.into(), sub: "Artist".into(), art: Some(format!("https://pic/{}", name_key(name))), ..Default::default() }
    }

    fn album(name: &str, by: &str) -> Card {
        Card { id: format!("album-{name}"), name: name.into(), sub: by.into(), ..Default::default() }
    }

    /// An upload put up by the channel or profile called `who`, as YouTube's or
    /// SoundCloud's answers list one (`sound`: SoundCloud's).
    fn upload(who: &str, sound: bool) -> Track {
        let (uri, link) = if sound { ("soundcloud:1", format!("https://soundcloud.com/{}", name_key(who))) } else { ("youtube:aaaaaaaaaaa", format!("https://www.youtube.com/channel/UC{}", name_key(who))) };
        Track { uri: uri.into(), name: "Some upload".into(), artists: who.into(), channel: link, ..Default::default() }
    }

    /// The answers a case is judged on.
    #[derive(Default)]
    struct Answers {
        spotify: Vec<Card>,
        catalogue: Vec<Card>,
        uploads: Vec<Track>,
        albums: Vec<Card>,
    }

    /// The search's top cards as a case states them: "none", "album", "artist:<name>",
    /// "album+artist:<name>" or "artist:<name>+album", in the order shown.
    fn top_for(q: &str, a: &Answers) -> String {
        let artist = meant_artist(q, &a.spotify, &a.catalogue, &a.uploads);
        let album = catalog::meant_album(q, &a.albums);
        let cards = top_cards(q, album, artist.as_ref());
        if cards.is_empty() {
            return "none".into();
        }
        cards.iter().map(|(is_artist, c)| if *is_artist { format!("artist:{}", c.name) } else { "album".into() }).collect::<Vec<_>>().join("+")
    }

    fn sp(names: &[&str]) -> Answers {
        Answers { spotify: names.iter().map(|n| artist(n)).collect(), ..Default::default() }
    }

    #[test]
    fn the_artist_a_search_names() {
        let iceman = || vec![album("ICEMAN", "Drake")];
        let yt = |names: &[&str]| Answers { uploads: names.iter().map(|n| upload(n, false)).collect(), ..Default::default() };
        let sc = |names: &[&str]| Answers { uploads: names.iter().map(|n| upload(n, true)).collect(), ..Default::default() };
        // (search, answers, the cards expected, why)
        let cases: Vec<(&str, Answers, &str, &str)> = vec![
            // Spelled the same, letter case and accents aside.
            ("drake", sp(&["Drake", "Drake Bell"]), "artist:Drake", "the name itself, beating a longer name it starts"),
            ("DRAKE", sp(&["Drake"]), "artist:Drake", "letter case aside"),
            ("beyonce", sp(&["Beyoncé"]), "artist:Beyoncé", "accents aside"),
            ("Beyoncé", Answers { albums: vec![album("BEYONCÉ", "Beyoncé")], ..sp(&["Beyoncé"]) }, "artist:Beyoncé", "a self-titled album: the search is the artist's name, the album would be 'beyonce beyonce'"),
            ("rosalia", sp(&["ROSALÍA"]), "artist:ROSALÍA", "accent and capitals aside"),
            ("sigur ros", sp(&["Sigur Rós"]), "artist:Sigur Rós", "accent aside"),
            ("bjork", sp(&["Björk"]), "artist:Björk", "umlaut aside"),
            // Punctuation and symbols.
            ("asap rocky", sp(&["A$AP Rocky"]), "artist:A$AP Rocky", "$ reads as s"),
            ("A$AP Rocky", sp(&["A$AP Rocky"]), "artist:A$AP Rocky", "typed as written"),
            ("tyler the creator", sp(&["Tyler, The Creator"]), "artist:Tyler, The Creator", "comma aside"),
            ("acdc", sp(&["AC/DC"]), "artist:AC/DC", "slash aside"),
            ("ac dc", sp(&["AC/DC"]), "artist:AC/DC", "spaces aside"),
            ("mr fingers", sp(&["Mr. Fingers"]), "artist:Mr. Fingers", "full stop aside"),
            ("nerd", sp(&["N.E.R.D"]), "artist:N.E.R.D", "dotted letters are one word"),
            ("suicideboys", sp(&["$uicideboy$"]), "artist:$uicideboy$", "$ reads as s"),
            ("$uicideboy$", sp(&["$uicideboy$"]), "artist:$uicideboy$", "typed as written"),
            ("will i am", sp(&["will.i.am"]), "artist:will.i.am", "dots and spaces aside"),
            ("pink", sp(&["P!nk"]), "artist:P!nk", "! between letters reads as i"),
            ("kesha", sp(&["Ke$ha"]), "artist:Ke$ha", "$ reads as s"),
            // A leading "The".
            ("the weeknd", sp(&["The Weeknd"]), "artist:The Weeknd", "spelled the same"),
            ("weeknd", sp(&["The Weeknd"]), "artist:The Weeknd", "a leading The left out"),
            ("the beatles", sp(&["The Beatles"]), "artist:The Beatles", "spelled the same"),
            ("beatles", sp(&["The Beatles"]), "artist:The Beatles", "a leading The left out"),
            // Short and ambiguous names.
            ("joji", sp(&["Joji"]), "artist:Joji", "four letters, spelled the same"),
            ("mf doom", sp(&["MF DOOM"]), "artist:MF DOOM", "spaces aside"),
            ("future", sp(&["Future", "Future Islands"]), "artist:Future", "a common word is still the name the service answers with"),
            ("drake bell", sp(&["Drake Bell", "Drake"]), "artist:Drake Bell", "the longer name typed whole"),
            ("drake", sp(&["Drake Bell"]), "artist:Drake Bell", "the start of the name the service answered first"),
            ("kanye", sp(&["Kanye West"]), "artist:Kanye West", "the start of the name the service answered first"),
            ("kanye", sp(&["Ye", "Kanye West"]), "none", "the start of a name only counts for the service's first answer"),
            ("kanye", sp(&["Kanye West", "Kanye"]), "artist:Kanye West", "the service's first answer beats someone it answered lower who is called just that"),
            ("kanye", Answers { uploads: vec![upload("Kanye", false)], ..sp(&["Kanye West"]) }, "artist:Kanye West", "and beats an uploader called just that"),
            ("kanye", Answers { catalogue: vec![artist("Kanye")], ..sp(&["Kanye West"]) }, "artist:Kanye", "a record service answering the name itself first is believed"),
            ("kanye", yt(&["Kanye West"]), "none", "an uploader's name must be typed whole"),
            ("ye", sp(&["Kanye West"]), "none", "a nickname the service doesn't answer with"),
            ("ye", sp(&["Ye"]), "artist:Ye", "two letters, spelled the same"),
            ("dra", sp(&["Drake"]), "none", "too short to be the start of a name or a slip"),
            ("a", sp(&["A"]), "none", "one letter names nobody"),
            // A song, or a song with its artist.
            ("one dance", sp(&["Drake"]), "none", "a song's name"),
            ("one dance", yt(&["Drake"]), "none", "a song's name, whoever put it up"),
            ("drake one dance", sp(&["Drake"]), "none", "a song with its artist: the songs answer it"),
            ("god's plan", sp(&["Drake"]), "none", "a song's name"),
            ("drake hotline bling", sp(&["Drake"]), "none", "a song with its artist"),
            // An album, and an artist sharing a name.
            ("weezer", Answers { albums: vec![album("Weezer", "Weezer")], ..sp(&["Weezer"]) }, "artist:Weezer", "a self-titled album: the search is the artist's name"),
            ("icemans", Answers { albums: iceman(), ..sp(&["Drake"]) }, "album", "a slip from the album's title"),
            ("icemans", Answers { albums: iceman(), ..sp(&["Drake", "Iceman"]) }, "album", "one slip doesn't stand for two things: an artist only close is left out beside an album"),
            ("icemans", Answers { albums: iceman(), uploads: vec![upload("ICEMANS", true)], ..sp(&["Drake"]) }, "album", "an uploader named after the album (seen live on SoundCloud) is left out beside it"),
            ("icemans", sc(&["ICEMANS"]), "artist:ICEMANS", "without an album, a SoundCloud name spelled the same is the artist"),
            ("drake iceman", Answers { albums: iceman(), ..sp(&["Drake"]) }, "album", "artist and title: the album (its artist leads the Artists shelf)"),
            ("iceman", Answers { albums: iceman(), ..sp(&["Drake", "Iceman"]) }, "album+artist:Iceman", "both spelled the same: the album first"),
            ("icemen", Answers { albums: iceman(), ..sp(&["Icemen"]) }, "artist:Icemen+album", "the artist's name exactly, the album's only close: the artist first"),
            // Slips of the keys.
            ("draek", sp(&["Drake"]), "artist:Drake", "two letters swapped"),
            ("kendrik lamar", sp(&["Kendrick Lamar"]), "artist:Kendrick Lamar", "a letter left out"),
            ("drakes", sp(&["Drake"]), "artist:Drake", "one letter more"),
            ("brake", sp(&["Drake"]), "artist:Drake", "one letter wrong is one slip (the service answered with Drake)"),
            ("deak", sp(&["Drake"]), "none", "two slips in a short name"),
            // Every service.
            ("lofi girl", yt(&["Lofi Girl"]), "artist:Lofi Girl", "a YouTube channel only"),
            ("drake", yt(&["DrakeVEVO"]), "artist:Drake", "VEVO taken off a channel's name"),
            ("drake", yt(&["Drake - Topic"]), "artist:Drake", "- Topic taken off a channel's name"),
            ("pierre bourne", sc(&["Pi'erre Bourne"]), "artist:Pi'erre Bourne", "a SoundCloud producer only"),
            // Other scripts.
            ("米津玄師", Answers { catalogue: vec![artist("米津玄師")], ..Default::default() }, "artist:米津玄師", "Japanese, spelled the same"),
            ("방탄소년단", sp(&["BTS"]), "none", "known limitation: the name in another script than the service spells it"),
            ("bts", sp(&["BTS"]), "artist:BTS", "three letters, spelled the same"),
            ("Ｔａｍｅ　Ｉｍｐａｌａ", sp(&["Tame Impala"]), "artist:Tame Impala", "full-width letters are the plain ones"),
            // Nothing much.
            ("", sp(&["Drake"]), "none", "empty"),
            ("   ", sp(&["Drake"]), "none", "only spaces"),
            ("the", sp(&["The The"]), "none", "only a word that names nobody"),
            ("official video", yt(&["Official Video"]), "none", "only words that say what kind of thing"),
            ("lyrics", yt(&["Lyrics"]), "none", "only words that say what kind of thing"),
            ("remix", sp(&["Remix"]), "none", "only words that say what kind of thing"),
            ("https://open.spotify.com/artist/3TVXtAsR1Inumwj472S9r4", sp(&["Drake"]), "none", "a link goes its own way"),
            ("https://www.youtube.com/@drake", yt(&["Drake"]), "none", "a link goes its own way"),
        ];
        let mut wrong = Vec::new();
        for (q, answers, want, why) in &cases {
            let got = top_for(q, answers);
            if got != *want {
                wrong.push(format!("{q:?}: wanted {want}, got {got} ({why})"));
            }
        }
        assert!(wrong.is_empty(), "{} of {} cases wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
    }

    #[test]
    fn one_artist_on_every_service_is_one_card() {
        let mut seen = Card { art: None, ..artist("Drake") };
        seen.id = "spotify-drake".into();
        let uploads = vec![upload("DrakeVEVO", false), upload("Drake", true)];
        let m = meant_artist("drake", &[seen.clone()], &[artist("Drake")], &uploads).unwrap();
        // Spotify's page; the first picture any gives (the catalogue's).
        assert_eq!((m.card.id.as_str(), m.card.name.as_str(), m.card.sub.as_str()), ("spotify-drake", "Drake", ""));
        assert_eq!(m.card.art.as_deref(), Some("https://pic/drake"));
        assert!(m.exact);
        assert_eq!(top_cards("drake", None, Some(&m)).len(), 1);
    }

    #[test]
    fn a_slip_of_the_keys_from_a_record_service_beats_an_uploader_spelled_the_same() {
        // "sexy redd": the catalogue's first answer is Sexyy Red (with her picture); a YouTube
        // or SoundCloud uploader called just "Sexy Redd" has no records and no picture.
        let stub = Answers { uploads: vec![upload("Sexy Redd", false)], ..sp(&["Sexyy Red", "Sexy Red Fan"]) };
        assert_eq!(top_for("sexy redd", &stub), "artist:Sexyy Red");
        let m = meant_artist("sexy redd", &stub.spotify, &[], &stub.uploads).unwrap();
        assert!(m.on_record && !m.exact);
        assert!(m.card.art.is_some());
        let sound = Answers { catalogue: vec![artist("Sexyy Red")], uploads: vec![upload("Sexy Redd", true)], ..Default::default() };
        assert_eq!(top_for("sexy redd", &sound), "artist:Sexyy Red");
        // Typed right, the record service's name stays.
        assert_eq!(top_for("sexyy red", &stub), "artist:Sexyy Red");
        // Not regressed: with nothing from a record service, an uploader spelled the same still is the artist.
        let only = Answers { uploads: vec![upload("Sexy Redd", false)], ..Default::default() };
        assert_eq!(top_for("sexy redd", &only), "artist:Sexy Redd");
        // And a record service's exact name anywhere beats its first answer's slip.
        let exact = sp(&["Sexyy Red", "Sexy Redd"]);
        assert_eq!(top_for("sexy redd", &exact), "artist:Sexy Redd");
    }
    #[test]
    fn an_artist_only_an_uploads_service_knows_opens_their_channel() {
        let m = meant_artist("pierre bourne", &[], &[], &[upload("Pi'erre Bourne", true)]).unwrap();
        assert_eq!((m.card.id.as_str(), m.card.sub.as_str()), ("https://soundcloud.com/pierrebourne", "SoundCloud"));
        let m = meant_artist("lofi girl", &[], &[], &[upload("Lofi Girl", false)]).unwrap();
        assert_eq!((m.card.id.as_str(), m.card.sub.as_str()), ("https://www.youtube.com/channel/UClofigirl", "YouTube"));
        // A YouTube channel's name as the artist's, whoever's record the upload carries.
        let carried = Track { uploader: "DrakeVEVO".into(), ..Track { artists: "Drake".into(), artist_id: "x".into(), ..upload("DrakeVEVO", false) } };
        assert_eq!(meant_artist("drake", &[], &[], &[carried]).unwrap().card.name, "Drake");
    }

    #[test]
    fn the_artist_card_asks_nothing_more_even_while_youtube_is_limited() {
        // YouTube limiting noobify answers nothing; the card comes from Spotify's answer.
        let src = Arc::new(Canned { spotify: Some(vec![song("spotify:track:1", "Drake", "One Dance", 173)]), spotify_artists: vec![artist("Drake")], ..Default::default() });
        let (found, sounds) = songs(src.clone(), "drake", true).unwrap();
        sounds.join().unwrap();
        assert_eq!(found.artist.as_ref().map(|m| m.card.name.as_str()), Some("Drake"));
        let asked: Vec<&str> = src.asked.lock().unwrap().iter().map(|(s, _)| *s).collect();
        let mut asked = asked;
        asked.sort();
        assert_eq!(asked, ["SoundCloud", "Spotify", "YouTube", "catalogue"], "each asked once, as before, and nothing more");
        // Without Spotify, from the catalogue's artists.
        let src = Arc::new(Canned { catalogue: vec![song("deezer:1", "Drake", "One Dance", 173)], catalogue_artists: vec![artist("Drake")], ..Default::default() });
        let (found, sounds) = songs(src.clone(), "drake", true).unwrap();
        // (SoundCloud is asked alongside, on its own thread: counted once it's done.)
        sounds.join().unwrap();
        assert_eq!(found.artist.map(|m| m.card.name), Some("Drake".into()));
        let mut asked: Vec<&str> = src.asked.lock().unwrap().iter().map(|(s, _)| *s).collect();
        asked.sort();
        assert_eq!(asked, ["SoundCloud", "YouTube", "catalogue"], "each asked once, and nothing more");
    }

    #[test]
    fn the_line_under_a_search_reads_naturally() {
        let records = |by: &str, n: usize| (0..n).map(|i| song(&format!("deezer:{i}"), by, &format!("Song {i}"), 180 + i as u32 * 10)).collect::<Vec<_>>();
        let drake = artist("Drake");
        // An artist: their songs lead.
        let found = Songs { tracks: records("Drake", 5), lead: 5, from_youtube: 17, from_catalogue: true, ..Default::default() };
        assert_eq!(subtitle(&found, Some(&drake)), "Songs by Drake, then 17 from YouTube");
        // An artist whose songs don't lead: where the songs come from, as without one.
        let found = Songs { tracks: records("Someone Else", 5), lead: 5, from_youtube: 17, from_catalogue: true, ..Default::default() };
        assert_eq!(subtitle(&found, Some(&drake)), "5 records, then 17 from YouTube");
        // An album, with or without its artist's card.
        let found = Songs { meant: Some((album("ICEMAN", "Drake"), Vec::new())), lead: 15, from_youtube: 19, from_catalogue: true, ..Default::default() };
        assert_eq!(subtitle(&found, None), "Songs from the album ICEMAN by Drake, then 19 from YouTube");
        assert_eq!(subtitle(&found, Some(&drake)), "Songs from the album ICEMAN by Drake, then 19 from YouTube");
        // Neither.
        let found = Songs { tracks: records("Vela", 5), lead: 5, from_youtube: 17, from_catalogue: true, ..Default::default() };
        assert_eq!(subtitle(&found, None), "5 records, then 17 from YouTube");
        let found = Songs { from_spotify: 20, from_youtube: 17, ..Default::default() };
        assert_eq!(subtitle(&found, None), "20 from Spotify, 17 from YouTube");
        // Nothing from YouTube: no "then 0".
        let found = Songs { tracks: records("Drake", 5), lead: 5, from_catalogue: true, ..Default::default() };
        assert_eq!(subtitle(&found, Some(&drake)), "Songs by Drake");
    }
}
