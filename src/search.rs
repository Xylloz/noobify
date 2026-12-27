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
    /// How many follow an artist one of the answers named (by their card's id), when
    /// the service said: nothing further is asked for it.
    fn fans(&self, _artist: &str) -> Option<u64> {
        None
    }
    /// How many releases an artist one of the answers named has (by their card's id),
    /// when the service said: nothing further is asked for it.
    fn releases(&self, _artist: &str) -> Option<u64> {
        None
    }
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
    fn fans(&self, artist: &str) -> Option<u64> {
        if catalog::is_found(artist) { catalog::fans(artist) } else { crate::api::fans(artist) }
    }
    fn releases(&self, artist: &str) -> Option<u64> {
        catalog::is_found(artist).then(|| catalog::releases(artist)).flatten()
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
/// and finding which of its songs anyone may play about 4 more. (The top bar asks by
/// `songs_as_found`, a song's versions by `every_version`.)
#[cfg(test)]
pub fn songs(src: Arc<dyn Sources>, q: &str, youtube: bool) -> Result<(Songs, crate::pool::Handle<Vec<Track>>), String> {
    asked(src, q, youtube, false, |_| {})
}

/// `songs`, for a song's versions (see `versions::look`): every upload YouTube answers
/// stays, the ones that are a record's own audio too. (The search shows such an upload
/// once, as the record; among the versions it is one to choose.)
pub fn every_version(src: Arc<dyn Sources>, q: &str, youtube: bool) -> Result<(Songs, crate::pool::Handle<Vec<Track>>), String> {
    asked(src, q, youtube, true, |_| {})
}

/// `songs`, and `first` is given what the record services answered (Spotify, the open
/// catalogue: their songs, albums and artists, and who or what the search names by
/// them) as soon as they have, while YouTube is still being asked: its search can take
/// seconds (see `youtube::search`), and the page need not wait for it. `first` is not
/// called when YouTube isn't asked (there is nothing to wait for), nor when the record
/// services found nothing. Nothing is asked that `songs` did not ask.
pub fn songs_as_found(src: Arc<dyn Sources>, q: &str, youtube: bool, first: impl FnOnce(&Songs)) -> Result<(Songs, crate::pool::Handle<Vec<Track>>), String> {
    asked(src, q, youtube, false, first)
}

/// `songs_as_found`; with `every_upload`, an upload that is one of the records stays
/// (see `every_version`).
fn asked(src: Arc<dyn Sources>, q: &str, youtube: bool, every_upload: bool, first: impl FnOnce(&Songs)) -> Result<(Songs, crate::pool::Handle<Vec<Track>>), String> {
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
    let (spotify, refused) = match src.spotify(q) {
        Some(Ok(found)) => (Some(found), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    let from_catalogue = spotify.is_none();
    // (The catalogue's albums are kept either way: they say which album a search
    // names, however it is typed.)
    let (records, albums, artists) = records.join().unwrap_or_default();
    // An artist the catalogue lists no release for, and none of whose songs this search
    // found either, is neither named nor recommended: nothing shows there is anything of
    // theirs to play. (One whose count it doesn't say stays.)
    let songs_found: Vec<Track> = records.iter().chain(spotify.iter().flat_map(|f| &f.tracks)).cloned().collect();
    let artists: Vec<Card> = artists.into_iter().filter(|a| !catalog::lists_no_releases(src.releases(&a.id)) || on_the_records(a, &songs_found)).collect();
    let records = if from_catalogue { records } else { Vec::new() };
    // A search that names an album ("iceman", "drake icemans") is answered with its
    // songs too, the most played first, two for each other song, and the album itself
    // leads the page. (Asked while YouTube is still answering.)
    let spotify_albums = spotify.as_ref().map(|f| f.albums.as_slice()).unwrap_or_default();
    let meant = match catalog::meant_album(q, spotify_albums) {
        Some(a) => src.spotify_album(&a.id).map(|songs| (a.clone(), songs)),
        None => catalog::meant_album(q, &albums).map(|a| (a.clone(), src.catalogue_album(&a.id))),
    };
    // (A single named like the search is the song itself, not an album.)
    let meant = meant.filter(|(_, songs)| songs.len() >= 4);
    let answered = Answered { spotify, records, albums, artists, meant, from_catalogue };
    let fans = |id: &str| src.fans(id);
    // (Spotify refusing and no records either: the search may yet fail, see below.)
    let may_fail = refused.is_some() && answered.records.is_empty();
    let uploads = match videos {
        Some(videos) => {
            let so_far = answered.with(q, Vec::new(), every_upload, &fans);
            if !may_fail && worth_a_first_paint(&so_far, answered.records.len()) {
                first(&so_far);
            }
            videos.join().unwrap_or_default()
        }
        None => Vec::new(),
    };
    match refused {
        Some(e) if uploads.is_empty() && answered.records.is_empty() => Err(e),
        _ => Ok((answered.with(q, uploads, every_upload, &fans), sounds)),
    }
}

/// Whether what the record services have answered so far is worth showing before
/// YouTube's uploads come: any of Spotify's songs or cards, the open catalogue's records
/// (`from_catalogue`: how many), its albums or artists, or the album the search names.
/// Nothing yet: no early page, only the whole one.
fn worth_a_first_paint(so_far: &Songs, from_catalogue: usize) -> bool {
    let cards = so_far.spotify.as_ref().is_some_and(|f| !f.albums.is_empty() || !f.artists.is_empty() || !f.playlists.is_empty());
    cards || so_far.from_spotify > 0 || from_catalogue > 0 || !so_far.tracks.is_empty() || !so_far.albums.is_empty() || !so_far.artists.is_empty() || so_far.meant.is_some()
}

/// What the record services answered a search with (see `songs_as_found`).
struct Answered {
    /// Spotify's whole answer, when it gave one.
    spotify: Option<SearchResults>,
    /// The catalogue's songs, when they are the records (see `Songs::from_catalogue`).
    records: Vec<Track>,
    albums: Vec<Card>,
    artists: Vec<Card>,
    meant: Option<(Card, Vec<Track>)>,
    from_catalogue: bool,
}

impl Answered {
    /// The search's songs with YouTube's uploads (`tracks`) among them (none yet: the
    /// records alone), in the order shown, and the artist all of it names. Nothing is asked.
    /// With `every_upload`, an upload that is one of the records stays (see `every_version`).
    fn with(&self, q: &str, mut tracks: Vec<Track>, every_upload: bool, fans: &dyn Fn(&str) -> Option<u64>) -> Songs {
        let (found, meant) = (self.spotify.clone(), self.meant.clone());
        let from_spotify = found.as_ref().map_or(0, |f| f.tracks.len());
        let others: Vec<Track> = found.iter().flat_map(|f| f.tracks.iter().cloned()).chain(self.records.iter().cloned()).collect();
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
        if !every_upload {
            tracks.retain(|t| !known.iter().any(|k| youtube::same_recording(k, t)));
        }
        let from_youtube = tracks.len();
        // (Naming an album, its songs lead: up to 15 records before YouTube's.)
        let records = known.clone();
        let (tracks, lead) = order(known, tracks, if meant.is_some() { 15 } else { 5 });
        // The artist the search names: from what has been answered already, never a
        // further request (so nothing more is asked while a service limits noobify).
        // Not one whose name is the title of a better known song (see `a_song_is_meant`).
        let spotify_artists = found.as_ref().map(|f| f.artists.as_slice()).unwrap_or_default();
        let artist = meant_artist_by(q, spotify_artists, &self.artists, &tracks, fans).filter(|m| !a_song_is_meant(q, m, &records, [spotify_artists, &self.artists])).map(with_face);
        Songs { tracks, lead, from_spotify, from_youtube, from_catalogue: self.from_catalogue, meant, spotify: found, albums: self.albums.clone(), artists: self.artists.clone(), artist }
    }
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
    /// (`main::nav_for` opens `ArtistRef::Channel` for that, which is still their artist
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
    meant_artist_by(q, spotify, catalogue, uploads, &|_| None)
}

/// Whether an artist spelled as the search is, whom `theirs` follow, is next to nobody
/// beside one a slip of the keys away whom `big` follow, in the same answer: the other
/// is followed by a thousand at least and a hundred times as many, and this one has no
/// picture (`blank`) or under a hundred following. A small artist with a picture and a
/// following of their own is never that.
fn nobody_beside(theirs: u64, blank: bool, big: u64) -> bool {
    big >= 1_000 && theirs.saturating_mul(100) <= big && (blank || theirs < 100)
}

/// `meant_artist`, knowing how many follow each artist the record services answered
/// with (`fans`, by the card's id; `None` where the service didn't say). Then a record
/// service's artist spelled as the search is, whom next to nobody follows, gives way to
/// the most followed artist of that same answer a slip of the keys away (see
/// `nobody_beside`): "sexy red" is Sexyy Red, whom the catalogue answers with beside a
/// "Sexy Red" of three followers and no picture. Without `fans` nothing gives way.
pub fn meant_artist_by(q: &str, spotify: &[Card], catalogue: &[Card], uploads: &[Track], fans: &dyn Fn(&str) -> Option<u64>) -> Option<Meant> {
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
    let mut how: Vec<Option<u8>> = named.iter().map(|n| close(n.0, n.1, &n.2.name)).collect();
    // 6 spelled the same, from a record service, but next to nobody follows them and the
    //   same answer has a much followed artist a slip of the keys away, who is then
    //   meant as surely as a slip from a first answer (3).
    for said in [Said::Spotify, Said::Catalogue] {
        let slips = (0..named.len()).filter(|&i| named[i].0 == said && matches!(how[i], Some(3 | 5)));
        let Some((known, big)) = slips.filter_map(|i| Some((i, fans(&named[i].2.id)?))).max_by_key(|&(i, n)| (n, std::cmp::Reverse(i))) else { continue };
        let mut gave_way = false;
        for i in 0..named.len() {
            let same = named[i].0 == said && matches!(how[i], Some(0 | 2));
            if same && fans(&named[i].2.id).is_some_and(|n| nobody_beside(n, named[i].2.art.is_none(), big)) {
                (how[i], gave_way) = (Some(6), true);
            }
        }
        if gave_way {
            how[known] = Some(3);
        }
    }
    let (how, best) = named.iter().zip(how).filter_map(|(n, how)| Some(((how?, n.0, n.1), n))).min_by_key(|(how, _)| *how)?;
    // One card for one name: the surest service's (their page there), with the first
    // picture any of them gives.
    let key = name_key(&best.2.name);
    let mut same: Vec<&(Said, usize, Card)> = named.iter().filter(|n| name_key(&n.2.name) == key).collect();
    same.sort_by_key(|n| (n.0, n.1));
    let mut card = same[0].2.clone();
    card.art = card.art.or_else(|| same.iter().find_map(|n| n.2.art.clone()));
    Some(Meant { card, exact: matches!(how.0, 0 | 2 | 4), on_record: matches!(same[0].0, Said::Spotify | Said::Catalogue) })
}

/// Whether the artist `a` is the one credited as `id` and `name`: by the id when the
/// credit and the artist are of one service (the catalogue's ids are never Spotify's);
/// by the name (`name_key`) when either id is empty or the two are of two services.
fn credited_as(a: &Card, id: &str, name: &str) -> bool {
    if id.is_empty() || a.id.is_empty() || catalog::is_found(id) != catalog::is_found(&a.id) {
        let key = name_key(&a.name);
        !key.is_empty() && name_key(name) == key
    } else {
        id == a.id
    }
}

/// Each artist a record credits, as (id, name); the first named for one that lists no
/// credits, by the id it carries.
fn credits_of(t: &Track) -> Vec<(&str, &str)> {
    match t.credits.is_empty() {
        false => t.credits.iter().map(|c| (c.1.as_str(), c.0.as_str())).collect(),
        true => t.artists.split(", ").enumerate().map(|(i, n)| (if i == 0 { t.artist_id.as_str() } else { "" }, n)).collect(),
    }
}

/// Whether any of `records` is by the artist `a` (see `credited_as`), so an artist is
/// never left out for a service that didn't say, or said in its own ids, whose a song is.
fn on_the_records(a: &Card, records: &[Track]) -> bool {
    records.iter().any(|t| credits_of(t).into_iter().any(|(id, name)| credited_as(a, id, name)))
}

/// A title as written, only folded (letter case, accents) and its letters and digits
/// kept: "Creep (Acoustic)" and "bad guy (with Justin Bieber)" stay apart from "creep"
/// and "bad guy", as `lyrics::norm` would not keep them.
fn plain_title(s: &str) -> String {
    crate::fold::fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether the search is a song's title rather than the artist `m`, who shares it. Only
/// when the record services themselves say so, both ways: the first record titled
/// exactly as the search (the whole title) is by the artist Spotify or the catalogue
/// answered first among the artists for these words; and not one of the records is
/// `m`'s own. Asked for "paint the town red", "blinding lights", "bad guy" or "creep", Deezer
/// answers the song's artist first and the namesake lower; asked for "tim mcgraw" or
/// "bad company", the artist themselves first. No following is compared (two services
/// count it differently). Anything not said, or said by two services, leaves `m`
/// meant. Only an artist spelled as the search is (`Meant::exact`) gives way: one a slip
/// of the keys away already gives way to the listener's own playlist spelled so (see
/// `top_result`).
fn a_song_is_meant(q: &str, m: &Meant, records: &[Track], answers: [&[Card]; 2]) -> bool {
    if !m.exact {
        return false;
    }
    // `m` must be one a record service answered with.
    if !answers.iter().any(|a| a.iter().any(|c| c.id == m.card.id && c.name == m.card.name)) {
        return false;
    }
    // (A search of symbols only, "$$$", is a name but no title.)
    let want = plain_title(q);
    if want.is_empty() {
        return false;
    }
    let Some(song) = records.iter().find(|t| plain_title(&t.name) == want) else { return false };
    // By the artist either service answered first: Spotify's own order may put the
    // namesake first where the catalogue puts the song's artist (names compare across
    // the two, see `credited_as`). Were `m` that first, the song would be theirs.
    let by_top = credits_of(song).first().is_some_and(|&(id, name)| answers.iter().filter_map(|a| a.first()).any(|top| credited_as(top, id, name)));
    let theirs = |t: &Track| credits_of(t).into_iter().any(|(id, name)| credited_as(&m.card, id, name));
    by_top && !records.iter().any(theirs)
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

/// What a search's top result can be.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind4 {
    Artist,
    Album,
    Song,
    Playlist,
}

/// One thing a search found that could be its top result: from the answers already in
/// (the top cards, the songs, the listener's own playlists), never asked for anew.
#[derive(Clone, Debug)]
pub struct Cand {
    pub kind: Kind4,
    pub name: String,
    /// Whose it is (an album's or a song's artist); empty for an artist.
    pub by: String,
    pub place: crate::arrange::Place,
    /// Its place in its own source's answer (for a top card, its place among those).
    pub rank: u8,
    /// The artist the search names, spelled as it is and known to a record service
    /// (`Meant::exact && on_record`, as `top_cards` takes them).
    pub exact_named: bool,
    /// The listener's own: a file on this PC, a song liked or kept, a playlist made here.
    pub in_library: bool,
    /// One of `top_cards`' cards.
    pub top: bool,
}

/// How well `q` names a thing called `name` (by `by`), 0 to 100: spelled as it is (or,
/// for an album, with its artist), the start of it, every word of it somewhere in the
/// name or whose it is, close to it word for word (`catalog::near`), or not at all.
pub fn text_match(q: &str, kind: Kind4, name: &str, by: &str) -> i32 {
    let (want, have) = (lyrics::norm(q), lyrics::norm(name));
    if want.is_empty() || have.is_empty() {
        return 0;
    }
    let album = kind == Kind4::Album && album_exact(q, &Card { name: name.to_owned(), sub: by.to_owned(), ..Default::default() });
    let artist = kind == Kind4::Artist && name_key(q) == name_key(name) && !name_key(q).is_empty();
    if have == want || album || artist {
        return 100;
    }
    if have.starts_with(&want) {
        return 70;
    }
    let words: Vec<String> = q.split_whitespace().map(lyrics::norm).filter(|w| !w.is_empty()).collect();
    let all = format!("{have}{}", lyrics::norm(by));
    if !words.is_empty() && words.iter().all(|w| all.contains(w.as_str())) {
        return 50;
    }
    let theirs: Vec<String> = format!("{name} {by}").split_whitespace().map(lyrics::norm).filter(|w| !w.is_empty()).collect();
    if !words.is_empty() && words.iter().all(|w| w.chars().count() >= 4 && theirs.iter().any(|t| catalog::near(w, t))) {
        return 30;
    }
    0
}

/// How sure a candidate is, the surest highest (see `top_result`).
fn score(q: &str, c: &Cand) -> i32 {
    use crate::arrange::Place;
    let text = text_match(q, c.kind, &c.name, &c.by);
    if text == 0 {
        return 0;
    }
    let kind = match c.kind {
        Kind4::Artist if text == 100 => 10,
        Kind4::Album if text >= 70 => 8,
        Kind4::Song => 6,
        Kind4::Playlist => 4,
        _ => 0,
    };
    let trust = if c.in_library || c.place == Place::Local {
        6
    } else if matches!(c.place, Place::Spotify | Place::Release) {
        4
    } else {
        0
    };
    text + kind + trust + 5i32.saturating_sub(c.rank as i32).max(0) + if c.exact_named { 8 } else { 0 }
}

/// Which of the sources is trusted first when all else is even.
fn place_order(p: crate::arrange::Place) -> u8 {
    use crate::arrange::Place;
    match p {
        Place::Local => 0,
        Place::Spotify => 1,
        Place::Release => 2,
        Place::YouTube => 3,
        Place::SoundCloud => 4,
    }
}

/// The search's top result among `c`, by its index: pure, the same for the same answers
/// however they are ordered. When `top_cards` gave cards (the album and artist the search
/// names), it is the first of those, as the page always led with, unless the listener
/// has a playlist named exactly as the search and the card is not. Otherwise the surest
/// of the rest (see `score`): spelled as searched beats the start of the name beats every
/// word in it; then an artist before an album, a song, a playlist; then Local, Spotify,
/// the catalogue, YouTube, SoundCloud; then each source's own order. Nothing that doesn't
/// match the search at all (`text_match` 0) is ever the top result.
pub fn top_result(q: &str, c: &[Cand]) -> Option<usize> {
    let own = c.iter().enumerate().filter(|(_, x)| x.kind == Kind4::Playlist && x.in_library && text_match(q, x.kind, &x.name, &x.by) == 100).min_by(|a, b| a.1.name.cmp(&b.1.name).then(a.0.cmp(&b.0))).map(|(i, _)| i);
    let card = c.iter().enumerate().filter(|(_, x)| x.top).min_by_key(|(i, x)| (x.rank, *i)).map(|(i, _)| i);
    if let Some(i) = card {
        let named = text_match(q, c[i].kind, &c[i].name, &c[i].by) == 100;
        return if named { Some(i) } else { own.or(Some(i)) };
    }
    c.iter()
        .enumerate()
        .map(|(i, x)| (i, x, score(q, x)))
        .filter(|(_, _, s)| *s > 0)
        .min_by(|a, b| b.2.cmp(&a.2).then(a.1.kind.cmp(&b.1.kind)).then(place_order(a.1.place).cmp(&place_order(b.1.place))).then(a.1.rank.cmp(&b.1.rank)).then(a.1.name.cmp(&b.1.name)).then(a.1.by.cmp(&b.1.by)).then(a.0.cmp(&b.0)))
        .map(|(i, _, _)| i)
}

/// Whether the top result, as it stands, may still give way once to an artist only
/// SoundCloud knows (as `soundcloud_late` lets one join the cards): only when it isn't
/// named exactly by the search. After that it stays, so it never flickers.
pub fn hero_may_change(q: &str, current: Option<&Cand>) -> bool {
    current.is_none_or(|c| text_match(q, c.kind, &c.name, &c.by) < 100)
}

/// An upload (YouTube's or SoundCloud's) the search names strongly: its title holds
/// every word of it, or it is by the artist the search names (`named`).
pub fn strong_non_catalogue(q: &str, t: &Track, named: Option<&str>) -> bool {
    text_match(q, Kind4::Song, &t.name, &t.artists) >= 50 || by_named(t, named)
}

/// Whether two songs are one: alike by title, lead artist and length (within 2 s, as the
/// search keeps one of a song's editions), or an upload of that very record.
pub fn one_song(a: &Track, b: &Track) -> bool {
    use crate::arrange::Place;
    let alike = lyrics::norm(&a.name) == lyrics::norm(&b.name) && crate::lead_artist(a) == crate::lead_artist(b) && a.duration_ms.abs_diff(b.duration_ms) <= 2000;
    let upload = |t: &Track| matches!(Place::of(&t.uri), Place::YouTube | Place::SoundCloud);
    alike || a.uri == b.uri || (upload(b) && !upload(a) && youtube::same_recording(a, b)) || (upload(a) && !upload(b) && youtube::same_recording(b, a))
}

/// What the songs beside a search's top result are worked out from, as one number: the
/// visit, the search, the source picked, the artist it names, the search's songs as shown
/// (so the filter, the sort and songs filled in where they are all count) and the
/// listener's own. The songs are worked out again only when it changes.
pub fn top_songs_key<'a>(visit: u64, q: &str, src: u8, named: Option<&str>, shown: impl Iterator<Item = &'a Track>, library: &[Track]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (visit, q, src, named).hash(&mut h);
    let each = |t: &Track, h: &mut std::collections::hash_map::DefaultHasher| (&t.uri, &t.name, &t.artists, t.duration_ms).hash(h);
    let mut n = 0usize;
    for t in shown {
        each(t, &mut h);
        n += 1;
    }
    // (Where the search's songs end and the listener's own begin.)
    n.hash(&mut h);
    for t in library {
        each(t, &mut h);
    }
    h.finish()
}

/// Words in a search that ask for uploads rather than records: a leak, a live take, a
/// remix and the like (each a word, or words in a row, of the search).
const UPLOAD_INTENT: [&[&str]; 22] = [&["unreleased"], &["leak"], &["leaks"], &["leaked"], &["remix"], &["sped", "up"], &["slowed"], &["reverb"], &["live"], &["freestyle"], &["demo"], &["type", "beat"], &["nightcore"], &["cover"], &["mashup"], &["edit"], &["og"], &["prod"], &["unplugged"], &["snippet"], &["session"], &["bootleg"]];

/// The words of `s`, lowercased, split at anything not a letter or digit.
fn plain_words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// Whether `words` hold `term`'s words, in a row.
fn holds(words: &[String], term: &[&str]) -> bool {
    words.windows(term.len()).any(|w| w.iter().zip(term).all(|(a, b)| a.as_str() == *b))
}

/// The upload words (`UPLOAD_INTENT`) the search `q` holds.
pub fn upload_intent(q: &str) -> Vec<&'static [&'static str]> {
    let words = plain_words(q);
    UPLOAD_INTENT.iter().copied().filter(|term| holds(&words, term)).collect()
}

/// Whether a song is by the artist the search names (its lead artist, a channel's
/// "- Topic" or "VEVO" left off).
fn by_named(t: &Track, named: Option<&str>) -> bool {
    named.is_some_and(|n| !name_key(n).is_empty() && name_key(channel_name(t.artists.split([',', '&']).next().unwrap_or_default())) == name_key(n))
}

/// Which source a song counts against, for `blend_top_songs`' fewer-of-one-source rule:
/// Spotify's and the catalogue's records are one; YouTube, SoundCloud and the
/// listener's own are each their own. (Its place in a tie, too: records first.)
fn blend_bucket(p: crate::arrange::Place) -> usize {
    use crate::arrange::Place;
    match p {
        Place::Spotify | Place::Release => 0,
        Place::YouTube => 1,
        Place::SoundCloud => 2,
        Place::Local => 3,
    }
}

/// What a song beside the top result gives up for each song from its source already
/// picked (the first nothing): one source's songs keep coming only while they are
/// clearly the better match.
const BLEND_REPEAT: [i32; 8] = [0, 6, 14, 24, 36, 50, 66, 84];

/// How well a song beside the top result fits the search, before the fewer-of-one-source
/// rule: how its title and artist match (`text_match`, or 50 by the artist the search
/// names, and 20 more for that), plus its own source's ranking of it (30 for its first,
/// a fifth less each place after), plus 15 for a record when the search asks for no upload
/// (`upload_intent`), or 15 for an upload whose title has the upload words asked for,
/// plus 12 for the listener's own that matches. None for an upload that doesn't match
/// the search when `floor` (songs from more than one source: an unrelated upload never
/// joins records). With upload words, the title is matched by the rest of the search too
/// (`core`), as titles keep "[Unreleased]" and the like in brackets the match leaves out;
/// an upload whose title hasn't the words asked for matches that way 10 less.
fn blend_score(q: &str, core: &str, t: &Track, named_as: Option<&str>, intent: &[&[&str]], bucket: usize, rank: usize, floor: bool) -> Option<i32> {
    let upload = bucket == 1 || bucket == 2;
    let asked = !intent.is_empty() && intent.iter().any(|term| holds(&plain_words(&t.name), term));
    let mut text = text_match(q, Kind4::Song, &t.name, &t.artists);
    if !intent.is_empty() && !core.is_empty() {
        let rest = text_match(core, Kind4::Song, &t.name, &t.artists);
        text = text.max(if upload && !asked { rest - 10 } else { rest }.max(0));
    }
    let named = by_named(t, named_as);
    if upload && floor && text < 50 && !strong_non_catalogue(q, t, named_as) {
        return None;
    }
    let matched = text.max(if named { 50 } else { 0 }) + if named { 20 } else { 0 };
    let ranked = if bucket == 3 { 0 } else { (30.0 * 0.8f32.powi(rank.min(30) as i32)).round() as i32 };
    let leaning = match bucket {
        0 if intent.is_empty() => 15,
        1 | 2 if asked => 15,
        3 if text >= 50 || named => 12,
        _ => 0,
    };
    Some(matched + ranked + leaning)
}

/// The search's "Songs" beside its top result: the `n` that fit it best from every source
/// at once (`tracks`, as the search orders them, each source's own order kept; and the
/// listener's own, `library`, as `on_this_pc` gives them). Each is scored (`blend_score`),
/// then picked best first, each pick from a source costing that source's next ones more
/// (`BLEND_REPEAT`): an artist's search leads with their records and still shows YouTube's
/// and SoundCloud's best, a search for a leak or a live take is mostly uploads, and a
/// search only records match keeps unrelated uploads out. Ties go to the higher score
/// before the cost, then records, YouTube, SoundCloud, the listener's own, then the order
/// given. One song once, wherever it is from. Pure: nothing is asked of any service.
pub fn blend_top_songs(q: &str, tracks: &[Track], library: &[Track], named: Option<&str>, n: usize) -> Vec<Track> {
    use crate::arrange::Place;
    let intent = upload_intent(q);
    // (The search without its upload words.)
    let mut words = plain_words(q);
    for term in &intent {
        while let Some(at) = words.windows(term.len()).position(|w| holds(w, term)) {
            words.drain(at..at + term.len());
        }
    }
    let core = words.join(" ");
    let buckets: Vec<usize> = tracks.iter().map(|t| blend_bucket(Place::of(&t.uri))).collect();
    // (A search kept to one source fills from it whatever its songs are called.)
    let floor = buckets.iter().any(|b| *b != buckets[0]) || (!library.is_empty() && !buckets.is_empty());
    let mut seen = [0usize; 4];
    let mut pool: Vec<(i32, usize, usize, &Track)> = Vec::new();
    for (i, (t, &b)) in tracks.iter().zip(&buckets).enumerate() {
        let rank = seen[b];
        seen[b] += 1;
        if let Some(score) = blend_score(q, &core, t, named, &intent, b, rank, floor) {
            pool.push((score, b, i, t));
        }
    }
    for (i, t) in library.iter().enumerate() {
        if let Some(score) = blend_score(q, &core, t, named, &intent, 3, i, floor) {
            pool.push((score, 3, tracks.len() + i, t));
        }
    }
    let mut out: Vec<Track> = Vec::new();
    let mut picked = [0usize; 4];
    let mut taken = vec![false; pool.len()];
    while out.len() < n {
        let best = pool
            .iter()
            .enumerate()
            .filter(|(j, (_, _, _, t))| !taken[*j] && !t.unloaded() && !out.iter().any(|o| one_song(o, t)))
            .map(|(j, &(score, b, i, _))| (j, score - BLEND_REPEAT[picked[b].min(BLEND_REPEAT.len() - 1)], score, b, i))
            .min_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.3.cmp(&b.3)).then(a.4.cmp(&b.4)));
        let Some((j, _, _, b, _)) = best else { break };
        taken[j] = true;
        picked[b] += 1;
        out.push(pool[j].3.clone());
    }
    out
}

/// The listener's own playlists (`lists`) whose names hold every word of `q`, those
/// named as searched first. Nothing is read but what is passed.
pub fn own_lists_matching(q: &str, lists: &[Card]) -> Vec<Card> {
    let words: Vec<String> = q.split_whitespace().map(lyrics::norm).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(bool, &Card)> = lists.iter().filter(|c| words.iter().all(|w| lyrics::norm(&c.name).contains(w.as_str()))).map(|c| (lyrics::norm(&c.name) != lyrics::norm(q), c)).collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1.clone()).collect()
}

/// A search's source filter (`All | Spotify | YouTube | SoundCloud | Local`), 0 to 4:
/// whether a thing from `place` is shown under it. "Spotify" takes the records in, the
/// open catalogue's too (the label says which).
pub fn source_shows(filter: u8, place: crate::arrange::Place) -> bool {
    use crate::arrange::Place;
    match filter {
        1 => matches!(place, Place::Spotify | Place::Release),
        2 => place == Place::YouTube,
        3 => place == Place::SoundCloud,
        4 => place == Place::Local,
        _ => true,
    }
}

/// Where a card is from, by its id (a card says nothing else of it): the catalogue's,
/// a YouTube channel or list, a SoundCloud profile, the listener's own (a playlist made
/// here, a file), else Spotify's.
pub fn card_place(id: &str) -> crate::arrange::Place {
    use crate::arrange::Place;
    if id.starts_with("own:") || crate::local::is_local(id) || id.starts_with("folder:") {
        Place::Local
    } else if crate::youtube::is_sound_link(id) || id.starts_with("soundcloud:") {
        Place::SoundCloud
    } else if catalog::is_found(id) {
        Place::Release
    } else if id.starts_with("https://") || (id.starts_with("PL") && id.len() != 22) || id.starts_with("youtube:") || id.starts_with("crate") {
        Place::YouTube
    } else {
        Place::Spotify
    }
}

/// What a top result stands for.
#[derive(Clone)]
pub enum Pick {
    /// One of the top cards (`true`: the artist).
    Card(bool, Card),
    Song(Track),
    /// One of the listener's own playlists.
    List(Card),
}

/// Everything already found that could be the top result, each with what it stands for:
/// the top cards (`top_cards`), the first songs as the search orders them, the
/// listener's own songs and playlists matching it. Nothing is asked of any service.
pub fn candidates(top: &[(bool, Card)], artist: Option<&Meant>, songs: &[Track], own_songs: &[Track], own_lists: &[Card]) -> Vec<(Cand, Pick)> {
    use crate::arrange::Place;
    let rank = |i: usize| i.min(u8::MAX as usize) as u8;
    let mut out: Vec<(Cand, Pick)> = Vec::new();
    for (i, (is_artist, c)) in top.iter().enumerate() {
        let kind = if *is_artist { Kind4::Artist } else { Kind4::Album };
        let exact_named = *is_artist && artist.is_some_and(|m| m.exact && m.on_record);
        let by = if *is_artist { String::new() } else { c.sub.clone() };
        out.push((Cand { kind, name: c.name.clone(), by, place: card_place(&c.id), rank: rank(i), exact_named, in_library: false, top: true }, Pick::Card(*is_artist, c.clone())));
    }
    for (i, t) in songs.iter().filter(|t| !t.unloaded()).take(12).enumerate() {
        out.push((Cand { kind: Kind4::Song, name: t.name.clone(), by: t.artists.clone(), place: Place::of(&t.uri), rank: rank(i), exact_named: false, in_library: false, top: false }, Pick::Song(t.clone())));
    }
    for (i, t) in own_songs.iter().take(12).enumerate() {
        out.push((Cand { kind: Kind4::Song, name: t.name.clone(), by: t.artists.clone(), place: Place::of(&t.uri), rank: rank(i), exact_named: false, in_library: true, top: false }, Pick::Song(t.clone())));
    }
    for (i, c) in own_lists.iter().enumerate() {
        out.push((Cand { kind: Kind4::Playlist, name: c.name.clone(), by: String::new(), place: card_place(&c.id), rank: rank(i), exact_named: false, in_library: true, top: false }, Pick::List(c.clone())));
    }
    out
}

/// How many searches are remembered (see `remembered`).
pub const RECENT: usize = 8;

/// The searches remembered, newest first, after `q` was searched for: it goes to the
/// top, once (whatever its capitals were before), and only the newest `RECENT` are
/// kept. Nothing is remembered of an empty search, nor of a link (which opens a page,
/// and may be a party's invite: see `crate::pasted`, `along::party_link`).
pub fn remembered(list: &[String], q: &str) -> Vec<String> {
    let q = q.trim();
    if q.is_empty() || q.contains("://") {
        return list.to_vec();
    }
    let mut out = vec![q.to_owned()];
    out.extend(forgotten(list, q));
    out.truncate(RECENT);
    out
}

/// The searches remembered without `q` (cleared from the list by its ×).
pub fn forgotten(list: &[String], q: &str) -> Vec<String> {
    let q = q.trim().to_lowercase();
    list.iter().filter(|was| was.trim().to_lowercase() != q).cloned().collect()
}

/// What a click in the list of recent searches asks for.
#[derive(Clone, PartialEq, Debug)]
pub enum RecentDo {
    /// Search for it again.
    Search(String),
    /// Forget this one.
    Forget(String),
    /// Forget them all.
    ForgetAll,
}

/// The list as it is after `what` (a search run again goes to the top).
pub fn recent_after(list: &[String], what: &RecentDo) -> Vec<String> {
    match what {
        RecentDo::Search(q) => remembered(list, q),
        RecentDo::Forget(q) => forgotten(list, q),
        RecentDo::ForgetAll => Vec::new(),
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    /// Recent searches: newest first, each once, the newest eight, with one cleared or
    /// all of them; kept with the settings on this PC and sent nowhere.
    #[test]
    fn recent_searches_are_kept_here_capped_and_cleared() {
        let list = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let mut kept = Vec::new();
        for q in ["burial", "  four tet ", "Burial", "", "   "] {
            kept = remembered(&kept, q);
        }
        assert_eq!(kept, list(&["Burial", "four tet"]));
        // A link is opened, not searched for: an invite or a private list is not kept.
        assert_eq!(remembered(&kept, "https://open.spotify.com/playlist/abc"), kept);
        assert_eq!(remembered(&kept, "noobify://party/abc"), kept);
        // Only the newest eight.
        for i in 0..20 {
            kept = remembered(&kept, &format!("search {i}"));
        }
        assert_eq!(kept.len(), RECENT);
        assert_eq!((kept[0].as_str(), kept[RECENT - 1].as_str()), ("search 19", "search 12"));
        // One cleared, whatever its capitals; then all.
        assert_eq!(recent_after(&kept, &RecentDo::Forget("SEARCH 15".into())).len(), RECENT - 1);
        assert!(!recent_after(&kept, &RecentDo::Forget("search 15".into())).contains(&"search 15".to_owned()));
        assert_eq!(recent_after(&kept, &RecentDo::Search("search 12".into()))[0], "search 12");
        assert_eq!(recent_after(&kept, &RecentDo::Search("search 12".into())).len(), RECENT);
        assert!(recent_after(&kept, &RecentDo::ForgetAll).is_empty());
        // Kept in the settings file (a field of `Config`, empty to begin with) and read
        // back from it: an older file without the field reads as none.
        assert!(crate::config::Config::default().recent_searches.is_empty());
        let saved = serde_json::to_string(&crate::config::Config { recent_searches: list(&["burial"]), ..Default::default() }).unwrap();
        assert_eq!(serde_json::from_str::<crate::config::Config>(&saved).unwrap().recent_searches, list(&["burial"]));
        assert!(serde_json::from_str::<crate::config::Config>("{}").unwrap().recent_searches.is_empty());
        // Nothing but the settings and the search box ever reads them: none goes to a
        // request, a log or the party.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || ["config.rs", "search.rs", "views.rs"].contains(&name.as_str()) {
                continue;
            }
            assert!(!std::fs::read_to_string(&path).unwrap().contains("recent_searches"), "{name}");
        }
        let views = include_str!("views.rs");
        // Read for the list; written after a search and after a click in the list.
        assert_eq!(views.matches("config::load().recent_searches").count(), 1);
        assert_eq!(views.matches("config::update(|c| c.recent_searches = crate::search::").count(), 2);
        assert_eq!(views.matches(".recent_searches").count(), 5);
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
        /// How many follow, and how many releases, each artist has (by id), where said.
        pub fans: Vec<(&'static str, u64)>,
        pub releases: Vec<(&'static str, u64)>,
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
        fn fans(&self, id: &str) -> Option<u64> {
            self.fans.iter().find(|f| f.0 == id).map(|f| f.1)
        }
        fn releases(&self, id: &str) -> Option<u64> {
            self.releases.iter().find(|f| f.0 == id).map(|f| f.1)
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

    fn cand(kind: Kind4, name: &str, by: &str, place: crate::arrange::Place, rank: u8) -> Cand {
        Cand { kind, name: name.into(), by: by.into(), place, rank, exact_named: false, in_library: false, top: false }
    }

    fn tr(uri: &str, name: &str, by: &str, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: by.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    /// Without top cards: an artist spelled as searched beats an album spelled so, which
    /// beats a song spelled so; only the start of a name loses to any of those.
    #[test]
    fn top_result_prefers_exact_artist_then_album_then_song() {
        use crate::arrange::Place;
        let q = "blond";
        let c = vec![cand(Kind4::Song, "Blond", "Someone", Place::Spotify, 0), cand(Kind4::Album, "Blond", "Frank Ocean", Place::Spotify, 0), cand(Kind4::Artist, "Blond", "", Place::Spotify, 0), cand(Kind4::Song, "Blonde Girl", "X", Place::Spotify, 0)];
        assert_eq!(top_result(q, &c), Some(2));
        assert_eq!(top_result(q, &c[..2]), Some(1));
        assert_eq!(top_result(q, &[c[0].clone(), c[3].clone()]), Some(0));
        // A song named as searched beats an album whose name only starts so.
        let d = vec![cand(Kind4::Album, "Blonde On Blonde", "Bob Dylan", Place::Spotify, 0), cand(Kind4::Song, "Blond", "Someone", Place::YouTube, 3)];
        assert_eq!(top_result(q, &d), Some(1));
    }

    /// Nothing that doesn't match the search at all is ever the top result, however
    /// high its own source put it.
    #[test]
    fn top_result_never_picks_a_zero_text_match() {
        use crate::arrange::Place;
        let c = vec![cand(Kind4::Artist, "Drake", "", Place::Spotify, 0), cand(Kind4::Song, "Hotline Bling", "Drake", Place::Spotify, 0)];
        assert_eq!(top_result("radiohead", &c), None);
        assert_eq!(top_result("", &c), None);
        assert_eq!(top_result("   ", &c), None);
        assert_eq!(top_result("anything", &[]), None);
        // (Every word somewhere in the name or whose it is is a match.)
        assert_eq!(top_result("drake hotline", &c), Some(1));
    }

    /// The same answers in any order give the same top result.
    #[test]
    fn top_result_tie_break_is_deterministic() {
        use crate::arrange::Place;
        let c = vec![
            cand(Kind4::Song, "Halo", "Beyonce", Place::YouTube, 0),
            cand(Kind4::Song, "Halo", "Beyonce", Place::SoundCloud, 0),
            cand(Kind4::Song, "Halo", "Beyonce", Place::Spotify, 0),
            cand(Kind4::Song, "Halo", "Beyonce", Place::Release, 0),
            cand(Kind4::Song, "Halo", "Other", Place::Spotify, 0),
            cand(Kind4::Playlist, "Halo", "", Place::Spotify, 0),
        ];
        let winner = |c: &[Cand]| top_result("halo", c).map(|i| (c[i].place, c[i].by.clone(), c[i].kind));
        let want = winner(&c);
        assert_eq!(want, Some((Place::Spotify, "Beyonce".into(), Kind4::Song)));
        // Every rotation and the reverse.
        for r in 0..c.len() {
            let mut d = c.clone();
            d.rotate_left(r);
            assert_eq!(winner(&d), want, "rotated {r}");
            d.reverse();
            assert_eq!(winner(&d), want, "reversed {r}");
        }
    }

    /// When `top_cards` gives cards, the top result is the first of them, in every case
    /// the cards' own test names (an album and an artist side by side, either first).
    #[test]
    fn top_result_matches_top_cards_when_those_exist() {
        let iceman = vec![album("ICEMAN", "Drake")];
        let cases: Vec<(&str, Vec<Card>, Vec<Card>)> = vec![
            ("drake", vec![], vec![artist("Drake")]),
            ("iceman", iceman.clone(), vec![artist("Drake")]),
            ("drake iceman", iceman.clone(), vec![artist("Drake")]),
            ("iceman", iceman.clone(), vec![artist("Iceman")]),
            ("beyonce", vec![album("BEYONCÉ", "Beyoncé")], vec![artist("Beyoncé")]),
            ("icemans", iceman.clone(), vec![]),
        ];
        for (q, albums, spotify) in cases {
            let meant = meant_artist(q, &spotify, &[], &[]);
            let album = catalog::meant_album(q, &albums);
            let top = top_cards(q, album, meant.as_ref());
            // Songs that match the search better than any card ever could.
            let songs = vec![tr("spotify:track:1", q, "Somebody", 200)];
            let c = candidates(&top, meant.as_ref(), &songs, &songs, &[]);
            let cands: Vec<Cand> = c.iter().map(|x| x.0.clone()).collect();
            let i = top_result(q, &cands).expect(q);
            match top.first() {
                Some((is_artist, card)) => match &c[i].1 {
                    Pick::Card(a, k) => assert!(*a == *is_artist && k.name == card.name, "{q}: {}", k.name),
                    _ => panic!("{q}: the top result isn't the first card"),
                },
                None => assert!(matches!(c[i].1, Pick::Song(_)), "{q}"),
            }
        }
        // A playlist of the listener's named exactly as searched outranks a card only
        // close to it, never one named exactly.
        let own = vec![Card { id: "own:1".into(), name: "Iceman".into(), ..Default::default() }];
        let near = vec![(false, album("ICEMAN Deluxe", "Drake"))];
        let c: Vec<Cand> = candidates(&near, None, &[], &[], &own).into_iter().map(|x| x.0).collect();
        assert_eq!(c[top_result("iceman", &c).unwrap()].kind, Kind4::Playlist);
        let exact = vec![(false, album("ICEMAN", "Drake"))];
        let c: Vec<Cand> = candidates(&exact, None, &[], &[], &own).into_iter().map(|x| x.0).collect();
        assert_eq!(c[top_result("iceman", &c).unwrap()].kind, Kind4::Album);
    }

    /// The top result gives way to an artist only SoundCloud knows only when the search
    /// doesn't name it exactly; and once it has, it stays.
    #[test]
    fn top_result_soundcloud_upgrade_only_when_current_is_not_exact() {
        use crate::arrange::Place;
        assert!(hero_may_change("iceman", None));
        assert!(!hero_may_change("iceman", Some(&cand(Kind4::Album, "ICEMAN", "Drake", Place::Spotify, 0))));
        assert!(!hero_may_change("drake", Some(&cand(Kind4::Artist, "Drake", "", Place::Spotify, 0))));
        assert!(hero_may_change("kyle dion", Some(&cand(Kind4::Song, "Kyle Dion Mix", "Somebody", Place::YouTube, 0))));
        // The upgraded one is SoundCloud's artist, named as searched: nothing replaces it.
        let up = cand(Kind4::Artist, "Kyle Dion", "", Place::SoundCloud, 0);
        assert!(!hero_may_change("kyle dion", Some(&up)));
    }

    /// The songs beside the top result: four in the search's order, then SoundCloud's
    /// surest upload, then the listener's own song, then the rest in order.
    #[test]
    fn early_paint_waits_for_something_and_takes_catalogue_records() {
        assert!(!worth_a_first_paint(&Songs::default(), 0));
        assert!(worth_a_first_paint(&Songs::default(), 3));
        assert!(worth_a_first_paint(&Songs { from_spotify: 1, ..Default::default() }, 0));
        assert!(worth_a_first_paint(&Songs { meant: Some((Card::default(), Vec::new())), ..Default::default() }, 0));
        assert!(worth_a_first_paint(&Songs { artists: vec![Card::default()], ..Default::default() }, 0));
    }

    #[test]
    fn top_songs_key_follows_what_the_songs_are_made_from() {
        let a = tr("spotify:track:a", "A", "X", 200);
        let b = tr("youtube:bbbbbbbbbbb", "B", "X", 200);
        let key = |src: u8, shown: &[&Track], library: &[Track]| top_songs_key(1, "x", src, None, shown.iter().copied(), library);
        let base = key(0, &[&a, &b], &[]);
        assert_eq!(base, key(0, &[&a, &b], &[]));
        // Another source, another filter or sort (the songs shown, in their order),
        // a song filled in where it is, or the listener's own: worked out again.
        assert_ne!(base, key(2, &[&a, &b], &[]));
        assert_ne!(base, key(0, &[&b], &[]));
        assert_ne!(base, key(0, &[&b, &a], &[]));
        let filled = Track { name: "B (Live)".into(), ..b.clone() };
        assert_ne!(base, key(0, &[&a, &filled], &[]));
        assert_ne!(base, key(0, &[&a], std::slice::from_ref(&b)));
        assert_ne!(base, top_songs_key(2, "x", 0, None, [&a, &b].into_iter(), &[]));
    }

    /// The best match first, then each source's best by how well it fits, a source's
    /// second and later songs costing more: records, YouTube's, SoundCloud's and the
    /// listener's own all show for a plain search. An unrelated upload is left out of a
    /// search from several sources, but fills a search kept to its one source.
    #[test]
    fn blend_top_songs_mixes_sources_by_relevance() {
        let q = "night drive";
        let tracks = vec![
            tr("spotify:track:1", "Night Drive", "A Artist", 200),
            tr("spotify:track:2", "Night Drive (Remastered)", "B Artist", 210),
            tr("spotify:track:3", "Night Drive Home", "C Artist", 220),
            tr("spotify:track:4", "Drive at Night", "D Artist", 230),
            tr("spotify:track:5", "Night Drive Five", "E Artist", 240),
            tr("youtube:aaaaaaaaaaa", "Night Drive (Live)", "F Artist", 250),
            tr("soundcloud:1", "night drive flip", "G Artist", 260),
            tr("soundcloud:2", "Totally Else", "H Artist", 270),
        ];
        let library = vec![tr("local:C:/m/nd.mp3", "Night Drive Demo", "Me", 180)];
        let uris = |top: Vec<Track>| top.into_iter().map(|t| t.uri).collect::<Vec<_>>();
        let top = uris(blend_top_songs(q, &tracks, &library, None, 6));
        assert_eq!(top, ["spotify:track:1", "spotify:track:2", "youtube:aaaaaaaaaaa", "soundcloud:1", "spotify:track:3", "local:C:/m/nd.mp3"]);
        let top = uris(blend_top_songs(q, &tracks[..6], &[], None, 6));
        assert_eq!(top, ["spotify:track:1", "spotify:track:2", "youtube:aaaaaaaaaaa", "spotify:track:3", "spotify:track:5", "spotify:track:4"]);
        // An unrelated upload doesn't join records...
        let weak = vec![tracks[0].clone(), tracks[7].clone()];
        assert_eq!(uris(blend_top_songs(q, &weak, &[], None, 6)), ["spotify:track:1"]);
        // ...but a search kept to SoundCloud shows what SoundCloud found.
        assert_eq!(uris(blend_top_songs(q, &tracks[6..], &[], None, 6)), ["soundcloud:1", "soundcloud:2"]);
        // Uploads by the artist the search names are strong whatever they're called.
        assert!(!strong_non_catalogue("night drive", &tracks[7], None));
        assert!(strong_non_catalogue("night drive", &tracks[7], Some("H Artist")));
        assert!(blend_top_songs(q, &[], &[], None, 6).is_empty());
    }

    fn artist_search() -> Vec<Track> {
        let mut tracks: Vec<Track> = ["Stronger", "Heartless", "Power", "Gold Digger", "Runaway", "Flashing Lights", "Touch the Sky", "All of the Lights"].iter().enumerate().map(|(i, n)| tr(&format!("spotify:track:{i}"), n, "Kanye West", 200 + i as u32 * 7)).collect();
        for (i, n) in ["Kanye West - Never Heard [Unreleased]", "Kanye West - Hurricane (Live at Glastonbury)", "Kanye West - Lost Tape [Unreleased]", "Kanye West - Late Snippet [Unreleased]"].iter().enumerate() {
            tracks.push(tr(&format!("youtube:yt{i:09}"), n, "Leak Vault", 300 + i as u32 * 11));
        }
        for (i, n) in ["kanye west - studio session (unreleased)", "kanye west - demo (unreleased)", "kanye west - flip (unreleased)", "kanye west - old tape (unreleased)"].iter().enumerate() {
            tracks.push(tr(&format!("soundcloud:{i}"), n, "sc archive", 400 + i as u32 * 13));
        }
        tracks
    }

    fn from(top: &[Track]) -> [usize; 3] {
        let mut n = [0; 3];
        for t in top {
            n[match crate::arrange::Place::of(&t.uri) {
                crate::arrange::Place::YouTube => 1,
                crate::arrange::Place::SoundCloud => 2,
                _ => 0,
            }] += 1;
        }
        n
    }

    /// An artist's search leads with their records, and YouTube's and SoundCloud's best
    /// still have a place among the eight.
    #[test]
    fn blend_top_songs_artist_search_leads_with_records_and_keeps_uploads() {
        let top = blend_top_songs("kanye", &artist_search(), &[], Some("Kanye West"), 8);
        assert_eq!(top.len(), 8);
        assert!(top[..2].iter().all(|t| t.uri.starts_with("spotify:")), "{:?}", top.iter().map(|t| &t.uri).collect::<Vec<_>>());
        let [records, youtube, soundcloud] = from(&top);
        assert!(records >= 3 && youtube >= 1 && soundcloud >= 1, "{records} {youtube} {soundcloud}");
    }

    /// A search for what isn't on record (unreleased, leaks, live takes) is mostly
    /// uploads, those named with the words asked for first.
    #[test]
    fn blend_top_songs_upload_intent_lets_uploads_lead() {
        let top = blend_top_songs("kanye unreleased", &artist_search(), &[], Some("Kanye West"), 8);
        assert_eq!(top.len(), 8);
        assert!(!top[0].uri.starts_with("spotify:"));
        let [records, youtube, soundcloud] = from(&top);
        assert!(youtube + soundcloud >= 5 && records <= 3, "{records} {youtube} {soundcloud}");
        assert_eq!(upload_intent("Playboi Carti leaks").len(), 1);
        assert_eq!(upload_intent("song sped up").len(), 1);
        assert!(upload_intent("kanye").is_empty() && upload_intent("olive garden").is_empty() && upload_intent("speed").is_empty());
    }

    /// A search only records match keeps unrelated uploads out of the eight.
    #[test]
    fn blend_top_songs_official_only_search_keeps_upload_noise_out() {
        let q = "bohemian rhapsody";
        let tracks = vec![
            tr("spotify:track:1", "Bohemian Rhapsody", "Queen", 354),
            tr("spotify:track:2", "Bohemian Rhapsody - Live Aid", "Queen", 380),
            tr("youtube:aaaaaaaaaaa", "Top 10 Funny Cats", "CatChannel", 600),
            tr("youtube:bbbbbbbbbbb", "My Vlog", "Someone", 500),
            tr("soundcloud:1", "mix 2019", "dj nobody", 3600),
        ];
        let top = blend_top_songs(q, &tracks, &[], Some("Queen"), 8);
        assert_eq!(top.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["spotify:track:1", "spotify:track:2"]);
    }

    /// One song once: the same record listed twice, a file of a song already shown, and
    /// a song liked here that is already in the search's songs.
    #[test]
    fn blend_top_songs_dedupes_same_recording_across_sources() {
        let q = "halo";
        let tracks = vec![
            tr("spotify:track:1", "Halo", "Beyoncé", 261),
            tr("spotify:track:9", "Halo", "Beyoncé", 262),
            tr("deezer:7", "Halo", "Beyoncé", 261),
            tr("spotify:track:2", "Halo (Live)", "Beyoncé, Somebody", 300),
        ];
        let library = vec![tr("local:C:/halo.mp3", "Halo", "Beyoncé", 260), tr("spotify:track:2", "Halo (Live)", "Beyoncé, Somebody", 300)];
        let top = blend_top_songs(q, &tracks, &library, None, 6);
        let uris: Vec<&str> = top.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris, ["spotify:track:1", "spotify:track:2"]);
    }

    /// The listener's own: songs on this PC and kept (as `on_this_pc` finds them, without
    /// the network) and playlists made here, by every word of the search.
    #[test]
    fn library_matches_find_local_and_own_playlists_without_network() {
        let here = vec![
            tr("local:C:/a.mp3", "Midnight City", "M83", 240),
            tr("youtube:bbbbbbbbbbb", "Midnight City (Live)", "M83", 250),
            tr("local:C:/b.mp3", "Wait", "M83", 300),
        ];
        let found = on_this_pc("midnight m83", here);
        assert_eq!(found.len(), 2);
        let lists = vec![
            Card { id: "own:1".into(), name: "Late midnight drives".into(), ..Default::default() },
            Card { id: "own:2".into(), name: "Midnight".into(), ..Default::default() },
            Card { id: "own:3".into(), name: "Gym".into(), ..Default::default() },
        ];
        let own = own_lists_matching("midnight", &lists);
        assert_eq!(own.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["own:2", "own:1"]);
        assert!(own_lists_matching(" ", &lists).is_empty());
        // And they can be the top result, as the listener's own.
        let c: Vec<Cand> = candidates(&[], None, &[], &found, &own).into_iter().map(|x| x.0).collect();
        let i = top_result("midnight", &c).unwrap();
        assert!(c[i].in_library);
        assert_eq!(c[i].kind, Kind4::Playlist);
    }

    /// The source filter is one rule for the songs, the top result and every shelf: a
    /// card's source is told from its id as a song's is from its uri.
    #[test]
    fn search_source_filter_applies_to_shelves_not_only_songs() {
        use crate::arrange::Place;
        assert_eq!(card_place("own:123"), Place::Local);
        assert_eq!(card_place("https://soundcloud.com/someone"), Place::SoundCloud);
        assert_eq!(card_place("https://www.youtube.com/channel/UCx"), Place::YouTube);
        assert_eq!(card_place("PLabc"), Place::YouTube);
        assert_eq!(card_place("deezer:42"), Place::Release);
        assert_eq!(card_place("4Z8W4fKeB5YxbusRsdQVPb"), Place::Spotify);
        let shelf = ["4Z8W4fKeB5YxbusRsdQVPb", "deezer:42", "https://www.youtube.com/channel/UCx", "https://soundcloud.com/someone", "own:1"];
        let kept = |f: u8| shelf.iter().filter(|id| source_shows(f, card_place(id))).count();
        assert_eq!([kept(0), kept(1), kept(2), kept(3), kept(4)], [5, 2, 1, 1, 1]);
        for p in Place::ALL {
            assert!(source_shows(0, p));
        }
        assert!(!source_shows(1, Place::YouTube) && !source_shows(4, Place::Spotify));
    }

    /// The catalogue's answer to "sexy red" (as Deezer gave it): Sexyy Red first, with
    /// her picture, then a "Sexy Red" with no picture whom `stub_fans` follow.
    fn sexy_red(stub_fans: u64, stub_first: bool) -> (Vec<Card>, impl Fn(&str) -> Option<u64>) {
        let stub = Card { art: None, ..artist("Sexy Red") };
        let mut cards = vec![artist("Sexyy Red"), stub, artist("PinkPantheress")];
        if stub_first {
            cards.swap(0, 1);
        }
        let fans = move |id: &str| match id {
            "id-sexyyred" => Some(80_865),
            "id-sexyred" => Some(stub_fans),
            "id-pinkpantheress" => Some(251_967),
            _ => None,
        };
        (cards, fans)
    }

    /// The search's top result by name, from the artists a record service answered with.
    fn top_named(q: &str, cards: &[Card], fans: &dyn Fn(&str) -> Option<u64>) -> String {
        let meant = meant_artist_by(q, &[], cards, &[], fans);
        let top = top_cards(q, None, meant.as_ref());
        let c = candidates(&top, meant.as_ref(), &[], &[], &[]);
        let cands: Vec<Cand> = c.iter().map(|x| x.0.clone()).collect();
        top_result(q, &cands).map(|i| cands[i].name.clone()).unwrap_or_default()
    }

    #[test]
    fn a_followed_artist_a_slip_away_beats_a_blank_stub_spelled_as_searched() {
        // "sexy red": a blank "Sexy Red" nobody follows, or three do, isn't who is meant.
        for stub_fans in [0, 3] {
            for stub_first in [false, true] {
                let (cards, fans) = sexy_red(stub_fans, stub_first);
                assert_eq!(top_named("sexy red", &cards, &fans), "Sexyy Red", "{stub_fans} fans, stub first: {stub_first}");
                let m = meant_artist_by("sexy red", &[], &cards, &[], &fans).unwrap();
                assert!(!m.exact && m.on_record);
                assert_eq!(m.card.art.as_deref(), Some("https://pic/sexyyred"));
                // The same from Spotify's answer.
                assert_eq!(meant_artist_by("sexy red", &cards, &[], &[], &fans).unwrap().card.name, "Sexyy Red");
                // And an uploader called just that doesn't take her place either.
                let m = meant_artist_by("sexy red", &[], &cards, &[upload("Sexy Red", false)], &fans).unwrap();
                assert_eq!(m.card.name, "Sexyy Red");
            }
        }
        // Spelled as she spells it, she is named exactly.
        let (cards, fans) = sexy_red(0, false);
        let m = meant_artist_by("sexyy red", &[], &cards, &[], &fans).unwrap();
        assert_eq!((m.card.name.as_str(), m.exact), ("Sexyy Red", true));
        // The same answers every time, whatever the order asked in.
        assert_eq!(top_named("sexy red", &cards, &fans), top_named("sexy red", &cards, &fans));
    }

    #[test]
    fn a_small_artist_spelled_as_searched_keeps_their_name() {
        // With a picture and a following of their own: theirs, however followed the other.
        let (mut cards, _) = sexy_red(0, false);
        cards[1] = artist("Sexy Red");
        let small = |id: &str| match id {
            "id-sexyyred" => Some(80_865),
            "id-sexyred" => Some(500),
            _ => None,
        };
        assert_eq!(top_named("sexy red", &cards, &small), "Sexy Red");
        // No picture, but followed about as much as the other: still theirs.
        let (cards, _) = sexy_red(0, false);
        let near = |id: &str| match id {
            "id-sexyyred" => Some(80_865),
            "id-sexyred" => Some(5_000),
            _ => None,
        };
        assert_eq!(top_named("sexy red", &cards, &near), "Sexy Red");
        // The other hardly followed either: nothing says who is meant but the spelling.
        let both_small = |id: &str| match id {
            "id-sexyyred" => Some(400),
            "id-sexyred" => Some(0),
            _ => None,
        };
        assert_eq!(top_named("sexy red", &cards, &both_small), "Sexy Red");
        // A service that doesn't say how many follow anyone: as before.
        assert_eq!(top_named("sexy red", &cards, &|_| None), "Sexy Red");
        assert_eq!(meant_artist("sexy red", &[], &cards, &[]).unwrap().card.name, "Sexy Red");
        // Nobody a slip away: a name spelled as searched is theirs, followed or not.
        let alone = vec![Card { art: None, ..artist("Sexy Red") }, artist("PinkPantheress")];
        assert_eq!(top_named("sexy red", &alone, &|_| Some(0)), "Sexy Red");
    }

    /// `Canned`, with YouTube answering only once it is let (`gate`), and who follows whom.
    struct Slow {
        answers: Canned,
        gate: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl Sources for Slow {
        fn youtube(&self, q: &str) -> Vec<Track> {
            let _ = self.gate.lock().unwrap().recv();
            self.answers.youtube(q)
        }
        fn soundcloud(&self, q: &str) -> Vec<Track> {
            self.answers.soundcloud(q)
        }
        fn catalogue(&self, q: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
            self.answers.catalogue(q)
        }
        fn spotify(&self, q: &str) -> Option<Result<SearchResults, String>> {
            self.answers.spotify(q)
        }
        fn spotify_album(&self, id: &str) -> Option<Vec<Track>> {
            self.answers.spotify_album(id)
        }
        fn catalogue_album(&self, id: &str) -> Vec<Track> {
            self.answers.catalogue_album(id)
        }
    }

    #[test]
    fn the_records_are_given_while_youtube_is_still_asked() {
        use std::sync::mpsc;
        let (let_go, gate) = mpsc::channel::<()>();
        let answers = Canned {
            catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180), song("deezer:3", "Vela", "High Tide", 200)],
            catalogue_artists: vec![artist("Vela")],
            youtube: vec![song("youtube:aaaaaaaaaaa", "Vela - Topic", "Low Tide (Live)", 240)],
            ..Default::default()
        };
        let src = Arc::new(Slow { answers, gate: Mutex::new(gate) });
        let (early_tx, early_rx) = mpsc::channel::<(Vec<String>, Vec<String>, usize)>();
        let asking = src.clone();
        let worker = std::thread::spawn(move || {
            let first = |so_far: &Songs| drop(early_tx.send((so_far.tracks.iter().map(|t| t.uri.clone()).collect(), so_far.artists.iter().map(|a| a.name.clone()).collect(), so_far.from_youtube)));
            songs_as_found(asking, "vela low tide", true, first).map(|(found, sounds)| (found, sounds.join().unwrap_or_default()))
        });
        // YouTube hasn't answered: the records and the artists are here all the same.
        let (uris, artists, from_youtube) = early_rx.recv_timeout(std::time::Duration::from_secs(20)).expect("the records, before YouTube answers");
        assert_eq!(uris, ["deezer:1", "deezer:3"]);
        assert_eq!(artists, ["Vela"]);
        assert_eq!(from_youtube, 0);
        assert!(!worker.is_finished(), "the whole answer waits for YouTube");
        let_go.send(()).unwrap();
        let (found, _) = worker.join().unwrap().unwrap();
        // Then the whole of it, as `songs` gives it, and nothing asked twice.
        assert_eq!(found.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["deezer:1", "deezer:3", "youtube:aaaaaaaaaaa"]);
        assert_eq!((found.lead, found.from_youtube), (2, 1));
        let mut asked: Vec<&str> = src.answers.asked.lock().unwrap().iter().map(|(s, _)| *s).collect();
        asked.sort();
        assert_eq!(asked, ["SoundCloud", "YouTube", "catalogue"]);
    }

    #[test]
    fn nothing_is_given_early_without_youtube_or_without_records() {
        let called = std::sync::atomic::AtomicUsize::new(0);
        let count = |_: &Songs| {
            called.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        };
        // YouTube isn't asked: the answer is whole at once, there is nothing to wait for.
        let src = Arc::new(Canned { catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs_as_found(src, "vela low tide", false, count).unwrap();
        assert_eq!((found.tracks.len(), called.load(std::sync::atomic::Ordering::Relaxed)), (1, 0));
        // The record services found nothing: only YouTube's answer makes a page.
        let src = Arc::new(Canned { youtube: vec![song("youtube:aaaaaaaaaaa", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs_as_found(src, "vela low tide", true, count).unwrap();
        assert_eq!((found.tracks.len(), called.load(std::sync::atomic::Ordering::Relaxed)), (1, 0));
    }

    /// A record of the catalogue's by one artist, credited by their id there.
    fn rec(uri: &str, by: &str, by_id: &str, name: &str) -> Track {
        Track { artist_id: by_id.into(), credits: vec![(by.into(), by_id.into())], ..song(uri, by, name, 200) }
    }

    /// An artist as the catalogue's search answers with them, under its id.
    fn named_artist(id: &str, name: &str) -> Card {
        Card { id: id.into(), ..artist(name) }
    }

    /// What the whole search (the catalogue answering, no Spotify, no YouTube) makes its
    /// top result, as "artist:", "album:", "song:… by …" or "playlist:"; and the artists
    /// it recommends (the Artists shelf).
    fn picked(q: &str, src: Canned) -> (String, Vec<String>) {
        picked_beside(q, src, &[])
    }

    /// `picked`, with the listener's own playlists that match the search (`own`).
    fn picked_beside(q: &str, src: Canned, own: &[Card]) -> (String, Vec<String>) {
        let (found, _) = songs(Arc::new(src), q, false).unwrap();
        let top = top_cards(q, found.meant.as_ref().map(|m| &m.0), found.artist.as_ref());
        let c = candidates(&top, found.artist.as_ref(), &found.tracks, &[], own);
        let i = top_result(q, &c.iter().map(|x| x.0.clone()).collect::<Vec<_>>()).expect(q);
        let what = match &c[i].1 {
            Pick::Card(true, k) => format!("artist:{}", k.name),
            Pick::Card(false, k) => format!("album:{}", k.name),
            Pick::Song(t) => format!("song:{} by {}", t.name, t.artists),
            Pick::List(k) => format!("playlist:{}", k.name),
        };
        (what, found.artists.iter().map(|a| a.name.clone()).collect())
    }

    /// "paint the town red", cut down: the catalogue's first song is Doja Cat's, its first
    /// artist Doja Cat, and second an artist called "Paint The Town Red" with as many
    /// releases as `namesake_releases` says and no song among the records.
    fn paint_the_town_red(namesake_releases: Option<u64>) -> Canned {
        Canned {
            catalogue: vec![rec("deezer:1", "Doja Cat", "deezer:a1", "Paint The Town Red"), rec("deezer:2", "Doja Cat", "deezer:a1", "Agora Hills")],
            catalogue_artists: vec![named_artist("deezer:a1", "Doja Cat"), named_artist("deezer:a2", "Paint The Town Red")],
            releases: [("deezer:a1", Some(40)), ("deezer:a2", namesake_releases)].into_iter().filter_map(|(id, n)| Some((id, n?))).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn an_artist_with_no_release_listed_and_no_song_found_is_left_out() {
        let (top, shelf) = picked("paint the town red", paint_the_town_red(Some(0)));
        assert_eq!(top, "song:Paint The Town Red by Doja Cat");
        assert_eq!(shelf, ["Doja Cat"]);
    }

    #[test]
    fn a_famous_song_beats_a_little_known_artist_of_its_name() {
        // "blinding lights" as Deezer answered it (2026-12-12): The Weeknd first among the
        // artists, the namesake (40 releases, 1,446 following) second; his song first
        // among the records, then others' songs of the name.
        let blinding = |artists: Vec<Card>| Canned {
            catalogue: vec![rec("deezer:1", "The Weeknd", "deezer:4050205", "Blinding Lights"), rec("deezer:2", "Teddy Swims", "deezer:64927672", "Blinding Lights"), rec("deezer:3", "Loi", "deezer:128991072", "Blinding Lights")],
            catalogue_artists: artists,
            releases: vec![("deezer:4050205", 91), ("deezer:992603", 40), ("deezer:5144372", 7)],
            fans: vec![("deezer:4050205", 14_868_459), ("deezer:992603", 1_446), ("deezer:5144372", 174)],
            ..Default::default()
        };
        let answered = vec![named_artist("deezer:4050205", "The Weeknd"), named_artist("deezer:992603", "Blinding Lights"), named_artist("deezer:5144372", "The Blinding Lights")];
        let (top, shelf) = picked("blinding lights", blinding(answered));
        assert_eq!((top.as_str(), shelf), ("song:Blinding Lights by The Weeknd", vec!["The Weeknd".to_owned(), "Blinding Lights".to_owned(), "The Blinding Lights".to_owned()]), "a namesake with releases is still recommended");
        // Without The Weeknd among the artists answered, nothing says the namesake is
        // the lesser: they stay.
        assert_eq!(picked("blinding lights", blinding(vec![named_artist("deezer:992603", "Blinding Lights")])).0, "artist:Blinding Lights");
        // "bad guy" as answered: Billie Eilish first, then "Badguy", "The Bad Guy", "Bad Guy".
        let bad_guy = |artists: Vec<Card>| Canned {
            catalogue: vec![rec("deezer:1", "Billie Eilish", "deezer:9635624", "bad guy"), rec("deezer:2", "Falling in Reverse", "deezer:1346116", "Bad Guy"), rec("deezer:3", "Billie Eilish", "deezer:9635624", "bad guy (with Justin Bieber)")],
            catalogue_artists: artists,
            ..Default::default()
        };
        let answered = vec![named_artist("deezer:9635624", "Billie Eilish"), named_artist("deezer:10966880", "Badguy"), named_artist("deezer:11452296", "The Bad Guy"), named_artist("deezer:806906", "Bad Guy")];
        assert_eq!(picked("bad guy", bad_guy(answered)).0, "song:bad guy by Billie Eilish");
        // A namesake the service answers first stays, however followed the other.
        assert_eq!(picked("bad guy", bad_guy(vec![named_artist("deezer:806906", "Bad Guy"), named_artist("deezer:9635624", "Billie Eilish")])).0, "artist:Bad Guy");
        // And Doja Cat's, with a namesake that has a release or two.
        assert_eq!(picked("paint the town red", paint_the_town_red(Some(2))).0, "song:Paint The Town Red by Doja Cat");
    }

    #[test]
    fn a_search_for_an_artist_still_finds_the_artist() {
        // A song titled as the search, by someone the artist outranks, leads the records.
        let drake = Canned {
            catalogue: vec![rec("deezer:1", "Small Rapper", "deezer:s", "Drake"), rec("deezer:2", "Drake", "deezer:d", "God's Plan")],
            catalogue_artists: vec![named_artist("deezer:d", "Drake"), named_artist("deezer:x", "Drake Bell")],
            fans: vec![("deezer:d", 30_000_000)],
            ..Default::default()
        };
        assert_eq!(picked("drake", drake).0, "artist:Drake");
        let doja = Canned { catalogue: vec![rec("deezer:1", "Doja Cat", "deezer:a1", "Say So")], catalogue_artists: vec![named_artist("deezer:a1", "Doja Cat")], ..Default::default() };
        assert_eq!(picked("doja cat", doja).0, "artist:Doja Cat");
        let frank = Canned {
            catalogue: vec![rec("deezer:1", "Tribute Band", "deezer:t", "Frank Ocean"), rec("deezer:2", "Frank Ocean", "deezer:f", "Pink + White")],
            catalogue_artists: vec![named_artist("deezer:f", "Frank Ocean")],
            fans: vec![("deezer:f", 5_000_000), ("deezer:t", 300)],
            ..Default::default()
        };
        assert_eq!(picked("frank ocean", frank).0, "artist:Frank Ocean");
        let sexy = Canned {
            catalogue: vec![rec("deezer:1", "Sexyy Red", "id-sexyyred", "Pound Town")],
            catalogue_artists: vec![artist("Sexyy Red"), Card { art: None, ..artist("Sexy Red") }],
            fans: vec![("id-sexyyred", 80_865), ("id-sexyred", 3)],
            ..Default::default()
        };
        assert_eq!(picked("sexy red", sexy).0, "artist:Sexyy Red");
        // A song of the name far down the records, by nobody answered first, doesn't take
        // the place of an artist spelled as searched.
        let sunflower = Canned {
            catalogue: vec![rec("deezer:1", "Someone", "deezer:x", "Sunflower Seeds"), rec("deezer:2", "Another", "deezer:y", "Yellow"), rec("deezer:3", "Nobody Known", "deezer:z", "Sunflower")],
            catalogue_artists: vec![named_artist("deezer:sf", "Sunflower")],
            ..Default::default()
        };
        assert_eq!(picked("sunflower", sunflower).0, "artist:Sunflower");
    }

    #[test]
    fn an_artist_whose_count_is_unsaid_or_who_has_only_singles_stays() {
        // Not said is not none: kept, and recommended.
        let (top, shelf) = picked("paint the town red", paint_the_town_red(None));
        assert_eq!((top.as_str(), shelf), ("song:Paint The Town Red by Doja Cat", vec!["Doja Cat".to_owned(), "Paint The Town Red".to_owned()]));
        // A single is a release (the catalogue's count is of every release).
        assert_eq!(picked("paint the town red", paint_the_town_red(Some(1))).1, ["Doja Cat", "Paint The Town Red"]);
        // And searched for by name, either is the top result.
        for releases in [vec![], vec![("deezer:v", 1)]] {
            let vela = Canned { catalogue: vec![rec("deezer:1", "Vela", "deezer:v", "Low Tide")], catalogue_artists: vec![named_artist("deezer:v", "Vela")], releases, ..Default::default() };
            assert_eq!(picked("vela", vela), ("artist:Vela".to_owned(), vec!["Vela".to_owned()]));
        }
    }

    #[test]
    fn a_self_titled_song_leaves_the_artist_the_top_result() {
        let src = Canned {
            catalogue: vec![rec("deezer:1", "Bad Company", "deezer:bc", "Bad Company"), rec("deezer:2", "Bad Company", "deezer:bc", "Feel Like Makin' Love")],
            catalogue_artists: vec![named_artist("deezer:bc", "Bad Company")],
            releases: vec![("deezer:bc", 30)],
            ..Default::default()
        };
        assert_eq!(picked("bad company", src).0, "artist:Bad Company");
        // Their song credited to a second entry of their name, followed more: still them.
        let twice = Canned {
            catalogue: vec![rec("deezer:1", "Bad Company", "deezer:bc2", "Bad Company")],
            catalogue_artists: vec![named_artist("deezer:bc", "Bad Company")],
            fans: vec![("deezer:bc", 500_000), ("deezer:bc2", 600_000)],
            ..Default::default()
        };
        assert_eq!(picked("bad company", twice).0, "artist:Bad Company");
        // Leading the records by a song of the same name, the artist the service puts first is still who is meant.
        let weezer = Canned {
            catalogue: vec![rec("deezer:1", "Weezer", "deezer:wz", "Weezer"), rec("deezer:2", "Someone Else", "deezer:se", "Weezer")],
            catalogue_artists: vec![named_artist("deezer:wz", "Weezer"), named_artist("deezer:se", "Someone Else")],
            ..Default::default()
        };
        assert_eq!(picked("weezer", weezer).0, "artist:Weezer");
    }

    #[test]
    fn an_artist_with_no_release_listed_but_songs_found_stays() {
        // Thierry Hazard: 17,570 following, no release listed, his songs in the answers.
        let hazard = |credit_id: &str| Canned {
            catalogue: vec![rec("deezer:1", "Thierry Hazard", credit_id, "Le jerk"), rec("deezer:2", "Thierry Hazard", credit_id, "Poupée psychédélique")],
            catalogue_artists: vec![named_artist("deezer:th", "Thierry Hazard")],
            releases: vec![("deezer:th", 0)],
            fans: vec![("deezer:th", 17_570)],
            ..Default::default()
        };
        assert_eq!(picked("thierry hazard", hazard("deezer:th")), ("artist:Thierry Hazard".to_owned(), vec!["Thierry Hazard".to_owned()]));
        // A song whose credit carries no id is theirs by name.
        assert_eq!(picked("thierry hazard", hazard("")), ("artist:Thierry Hazard".to_owned(), vec!["Thierry Hazard".to_owned()]));
        // Credited by id to someone else of that name: not theirs, and they go.
        assert_eq!(picked("thierry hazard", hazard("deezer:other")).1, Vec::<String>::new());
        // No release listed and none of their songs found: left out, named or not.
        let nobody = Canned {
            catalogue: vec![rec("deezer:1", "Someone Else", "deezer:se", "Nobody Here At All")],
            catalogue_artists: vec![named_artist("deezer:nh", "Nobody Here"), named_artist("deezer:se", "Someone Else")],
            releases: vec![("deezer:nh", 0), ("deezer:se", 3)],
            ..Default::default()
        };
        let (top, shelf) = picked("nobody here", nobody);
        assert_ne!(top, "artist:Nobody Here");
        assert_eq!(shelf, ["Someone Else"]);
    }

    /// "paint the town red" as Deezer answered it (2026-12-12): its artist search, in
    /// order, with each one's id, releases (`nb_album`), following and whether it had a
    /// picture of its own; and its song search, Doja Cat's song first and four of the
    /// first five hers, one by Ned Gee. (The other songs' titles and ids, Ned Gee's id
    /// and place, and whether Red House Painters and Paint The Town Rad! had pictures
    /// weren't noted: those are stand-ins, marked.)
    #[test]
    fn paint_the_town_red_as_the_catalogue_answers_it() {
        let pic = |p: &str| format!("https://cdn-images.dzcdn.net/images/artist/{p}/500x500-000000-80-0-0.jpg");
        let answer = serde_json::json!({"data": [
            {"id": 5578942u64, "name": "Doja Cat", "nb_album": 56, "nb_fan": 2_538_167u64, "picture_big": pic("00000000000000000000000000000001"), "type": "artist"},
            {"id": 1326410u64, "name": "Paint The Town Red", "nb_album": 2, "nb_fan": 138, "picture_big": pic("00000000000000000000000000000002"), "type": "artist"},
            {"id": 420004702u64, "name": "Paint The Town Red", "nb_album": 1, "nb_fan": 0, "picture_big": pic(""), "type": "artist"},
            // (Stand-in: no picture said for these two.)
            {"id": 2068u64, "name": "Red House Painters", "nb_album": 8, "nb_fan": 9064, "type": "artist"},
            {"id": 171390417u64, "name": "Paint The Town Rad!", "nb_album": 2, "nb_fan": 6, "type": "artist"},
        ]});
        let doja = |uri: &str, name: &str| rec(uri, "Doja Cat", "deezer:5578942", name);
        let src = Canned {
            catalogue: vec![
                doja("deezer:t1", "Paint The Town Red"),
                // (Stand-ins: titles and ids.)
                doja("deezer:t2", "Paint The Town Red (Clean)"),
                doja("deezer:t3", "Paint The Town Red (Sped Up)"),
                doja("deezer:t4", "Paint The Town Red (Instrumental)"),
                rec("deezer:t5", "Ned Gee", "", "Paint The Town Red"),
            ],
            catalogue_artists: catalog::found_artists(&answer),
            fans: vec![("deezer:5578942", 2_538_167), ("deezer:1326410", 138), ("deezer:420004702", 0), ("deezer:2068", 9064), ("deezer:171390417", 6)],
            releases: vec![("deezer:5578942", 56), ("deezer:1326410", 2), ("deezer:420004702", 1), ("deezer:2068", 8), ("deezer:171390417", 2)],
            ..Default::default()
        };
        let (top, shelf) = picked("paint the town red", src);
        assert_eq!(top, "song:Paint The Town Red by Doja Cat");
        // The namesake with two albums and a picture stays among the artists; the one
        // nobody follows with the grey stand-in, and the six-following one without a
        // picture, are left out as before (`catalog::too_few_fans`).
        assert_eq!(shelf, ["Doja Cat", "Paint The Town Red", "Red House Painters"]);
    }

    #[test]
    fn a_playlist_of_ones_own_named_as_searched_wins_where_it_did() {
        let own = [Card { id: "own:1".into(), name: "Lumen".into(), ..Default::default() }];
        let lumen = |artists: Vec<Card>| Canned {
            catalogue: vec![rec("deezer:1", "Big Artist", "deezer:big", "Lumen")],
            catalogue_artists: artists,
            fans: vec![("deezer:big", 1_000_000), ("deezer:ls", 400)],
            ..Default::default()
        };
        // No artist of the name: a song spelled as searched and the listener's playlist
        // spelled so tie, and the song leads (as it did before any of this).
        assert_eq!(picked_beside("lumen", lumen(vec![]), &own).0, "song:Lumen by Big Artist");
        // An artist only a slip of the keys away ("Lumens") never outranked that playlist,
        // and still doesn't: the playlist, not the song.
        let lumens = vec![named_artist("deezer:big", "Big Artist"), named_artist("deezer:ls", "Lumens")];
        assert_eq!(picked_beside("lumen", lumen(lumens), &own).0, "playlist:Lumen");
    }

    /// An artist the catalogue lists no release for, whose songs this search found on
    /// Spotify: Spotify credits them by its own id (non-empty), which is never the
    /// catalogue's, so the name says whose they are. (The Spotify id is a stand-in.)
    #[test]
    fn an_artist_with_no_release_listed_stays_for_songs_of_theirs_from_spotify() {
        let src = Canned {
            spotify: Some(vec![rec("spotify:track:1", "Thierry Hazard", "3RqVQbFQhUjB5kCJQjZBkM", "Le jerk")]),
            catalogue_artists: vec![named_artist("deezer:th", "Thierry Hazard")],
            releases: vec![("deezer:th", 0)],
            ..Default::default()
        };
        assert_eq!(picked("thierry hazard", src), ("artist:Thierry Hazard".to_owned(), vec!["Thierry Hazard".to_owned()]));
    }

    /// "tim mcgraw": Deezer's artists as it answered them (2026-12-12), Tim McGraw first.
    fn tim_mcgraw_answered() -> Vec<Card> {
        [("deezer:333", "Tim McGraw"), ("deezer:347", "Kenny Chesney"), ("deezer:8638", "Blake Shelton"), ("deezer:4770", "Brooks & Dunn"), ("deezer:2554", "Brad Paisley"), ("deezer:281865", "The Chicks")].iter().map(|(id, n)| named_artist(id, n)).collect()
    }

    #[test]
    fn an_artist_answered_first_keeps_their_name_against_a_famous_song_of_it() {
        // Taylor Swift's "Tim McGraw" leading the records (a stand-in: Deezer led with
        // Post Malone's "Wrong Ones", then Tim McGraw's own), her following (a stand-in)
        // far above his. Tim McGraw is the artist the catalogue answered first.
        let tim = |artists: Vec<Card>| Canned {
            catalogue: vec![rec("deezer:s1", "Taylor Swift", "deezer:ts", "Tim McGraw"), rec("deezer:s2", "Tim McGraw", "deezer:333", "Don't Take The Girl"), rec("deezer:s3", "Tim McGraw", "deezer:333", "Humble And Kind")],
            catalogue_artists: artists,
            fans: vec![("deezer:333", 380_977), ("deezer:ts", 12_000_000)],
            releases: vec![("deezer:333", 46)],
            ..Default::default()
        };
        assert_eq!(picked("tim mcgraw", tim(tim_mcgraw_answered())).0, "artist:Tim McGraw");
        // Even answered below her, songs of his own among the records keep him.
        assert_eq!(picked("tim mcgraw", tim(vec![named_artist("deezer:ts", "Taylor Swift"), named_artist("deezer:333", "Tim McGraw")])).0, "artist:Tim McGraw");
        // The records as Deezer answered them: his own.
        let real = Canned { catalogue: vec![rec("deezer:r1", "Post Malone", "deezer:7543848", "Wrong Ones"), rec("deezer:r2", "Tim McGraw", "deezer:333", "Don't Take The Girl")], catalogue_artists: tim_mcgraw_answered(), ..Default::default() };
        assert_eq!(picked("tim mcgraw", real).0, "artist:Tim McGraw");
    }

    #[test]
    fn a_spotify_artist_answered_first_keeps_their_name_with_nothing_said_of_following() {
        // Spotify's answer: the artist first, no following said, and the only record of
        // the name someone else's whom Spotify didn't answer at all. (Stand-in ids.)
        let src = Canned {
            spotify: Some(vec![rec("spotify:track:1", "Taylor Swift", "06HL4z0CvFAxyc27GXpf02", "Tim McGraw")]),
            spotify_artists: vec![named_artist("6roFdX1y5BYSbp60OTJWMd", "Tim McGraw")],
            ..Default::default()
        };
        assert_eq!(picked("tim mcgraw", src).0, "artist:Tim McGraw");
    }

    #[test]
    fn a_remix_or_cover_titled_after_an_artist_is_not_the_song_meant() {
        // "Creep (Acoustic)" is not "Creep", even by the artist answered first.
        let creep = |songs: Vec<Track>| Canned {
            catalogue: songs,
            catalogue_artists: vec![named_artist("deezer:399", "Radiohead"), named_artist("deezer:13046819", "Creepy Nuts"), named_artist("deezer:490681", "Creep")],
            releases: vec![("deezer:399", 45), ("deezer:13046819", 44), ("deezer:490681", 79)],
            ..Default::default()
        };
        assert_eq!(picked("creep", creep(vec![rec("deezer:1", "Radiohead", "deezer:399", "Creep (Acoustic)"), rec("deezer:2", "Creepy Nuts", "deezer:13046819", "Otonoke")])).0, "artist:Creep");
        // Radiohead's "Creep" itself, as Deezer answered it first: the song.
        assert_eq!(picked("creep", creep(vec![rec("deezer:1", "Radiohead", "deezer:399", "Creep"), rec("deezer:2", "Stone Temple Pilots", "deezer:4435", "Creep")])).0, "song:Creep by Radiohead");
        // The first "Creep" by someone the service didn't answer first: the artist.
        assert_eq!(picked("creep", creep(vec![rec("deezer:1", "Stone Temple Pilots", "deezer:4435", "Creep"), rec("deezer:2", "Radiohead", "deezer:399", "Creep")])).0, "artist:Creep");
        // A cover named after the artist, by someone not answered: the artist.
        let drake = Canned { catalogue: vec![rec("deezer:1", "Cover Kids", "deezer:ck", "Drake (Cover)")], catalogue_artists: vec![named_artist("deezer:d", "Drake")], ..Default::default() };
        assert_eq!(picked("drake", drake).0, "artist:Drake");
    }

    #[test]
    fn a_credit_without_an_id_is_not_taken_for_an_artist_without_one() {
        // Spotify's answer with no id said for the namesake, nor for the credit of Doja
        // Cat's song: an empty id is nobody's, so her song is not the namesake's.
        let src = Canned {
            spotify: Some(vec![rec("spotify:track:1", "Doja Cat", "", "Paint The Town Red")]),
            spotify_artists: vec![named_artist("5cj0lLjcoR7YOSnhnX0Po5", "Doja Cat"), named_artist("", "Paint The Town Red")],
            ..Default::default()
        };
        assert_eq!(picked("paint the town red", src).0, "song:Paint The Town Red by Doja Cat");
    }

    #[test]
    fn a_search_of_symbols_names_no_song_titled_in_symbols() {
        // "$$$" reads as "sss" for a name, but a title has nothing to compare it by.
        let src = Canned {
            catalogue: vec![rec("deezer:1", "Someone", "deezer:a", "???")],
            catalogue_artists: vec![named_artist("deezer:a", "Someone"), named_artist("deezer:b", "$$$")],
            ..Default::default()
        };
        assert_eq!(picked("$$$", src).0, "artist:$$$");
    }

    /// Signed in to Spotify: its answer for "paint the town red" with the namesake first
    /// (Spotify's order here is a stand-in, as are its ids), its first song Doja Cat's;
    /// the catalogue's artists as Deezer answered them, or none (`deezer`).
    fn signed_in_paint(deezer: Vec<Card>) -> Canned {
        Canned {
            spotify: Some(vec![rec("spotify:track:1", "Doja Cat", "sp-doja", "Paint The Town Red"), rec("spotify:track:2", "Doja Cat", "sp-doja", "Agora Hills")]),
            spotify_artists: vec![named_artist("sp-pttr", "Paint The Town Red"), named_artist("sp-doja", "Doja Cat")],
            catalogue_artists: deezer,
            ..Default::default()
        }
    }

    #[test]
    fn signed_in_the_song_wins_when_either_service_answers_its_artist_first() {
        let deezer = vec![named_artist("deezer:5578942", "Doja Cat"), named_artist("deezer:1326410", "Paint The Town Red")];
        assert_eq!(picked("paint the town red", signed_in_paint(deezer)).0, "song:Paint The Town Red by Doja Cat");
        // No artists from the catalogue: nothing says Doja Cat comes first, the artist stays.
        assert_eq!(picked("paint the town red", signed_in_paint(Vec::new())).0, "artist:Paint The Town Red");
    }

    #[test]
    fn signed_in_an_artist_with_songs_of_their_own_stays_whoever_is_answered_first() {
        // (Spotify's ids and orders are stand-ins; the catalogue's are as Deezer answered.)
        let signed_in = |q: &str, spotify_artists: Vec<Card>, songs: Vec<Track>, deezer: Vec<Card>| picked(q, Canned { spotify: Some(songs), spotify_artists, catalogue_artists: deezer, ..Default::default() }).0;
        let sp = |id: &str, name: &str| named_artist(id, name);
        // Taylor Swift's "Tim McGraw" first, his own songs after.
        let tim = vec![rec("spotify:track:1", "Taylor Swift", "sp-ts", "Tim McGraw"), rec("spotify:track:2", "Tim McGraw", "sp-tm", "Humble And Kind")];
        assert_eq!(signed_in("tim mcgraw", vec![sp("sp-tm", "Tim McGraw")], tim.clone(), tim_mcgraw_answered()), "artist:Tim McGraw");
        // Even were Taylor Swift the first artist of either answer.
        assert_eq!(signed_in("tim mcgraw", vec![sp("sp-ts", "Taylor Swift"), sp("sp-tm", "Tim McGraw")], tim.clone(), vec![named_artist("deezer:ts", "Taylor Swift"), named_artist("deezer:333", "Tim McGraw")]), "artist:Tim McGraw");
        // Five Finger Death Punch's "Bad Company" first, the band's own after.
        let company = vec![rec("spotify:track:1", "Five Finger Death Punch", "sp-ffdp", "Bad Company"), rec("spotify:track:2", "Bad Company", "sp-bc", "Feel Like Makin' Love")];
        let deezer = vec![named_artist("deezer:3613", "Bad Company"), named_artist("deezer:3381", "Journey"), named_artist("deezer:2210", "Peter Frampton")];
        assert_eq!(signed_in("bad company", vec![sp("sp-bc", "Bad Company")], company.clone(), deezer), "artist:Bad Company");
        assert_eq!(signed_in("bad company", vec![sp("sp-bc", "Bad Company")], company, vec![named_artist("deezer:158710", "Five Finger Death Punch")]), "artist:Bad Company");
        // Drake, and Weezer with their self-titled song.
        let drake = vec![rec("spotify:track:1", "Small Rapper", "sp-sr", "Drake"), rec("spotify:track:2", "Drake", "sp-d", "God's Plan")];
        assert_eq!(signed_in("drake", vec![sp("sp-d", "Drake")], drake, vec![named_artist("deezer:sr", "Small Rapper"), named_artist("deezer:d", "Drake")]), "artist:Drake");
        let weezer = vec![rec("spotify:track:1", "Weezer", "sp-wz", "Weezer"), rec("spotify:track:2", "Someone Else", "sp-se", "Weezer")];
        assert_eq!(signed_in("weezer", vec![sp("sp-wz", "Weezer")], weezer, vec![named_artist("deezer:se", "Someone Else"), named_artist("deezer:wz", "Weezer")]), "artist:Weezer");
        // A famous artist only Spotify knows, the catalogue answering another first (or
        // only another), whose song of that name leads Spotify's songs.
        let famous = vec![rec("spotify:track:1", "Other", "sp-o", "Famous"), rec("spotify:track:2", "Famous", "sp-f", "Big Hit")];
        assert_eq!(signed_in("famous", vec![sp("sp-f", "Famous")], famous.clone(), vec![named_artist("deezer:o", "Other"), named_artist("deezer:f", "Famous")]), "artist:Famous");
        assert_eq!(signed_in("famous", vec![sp("sp-f", "Famous")], famous, vec![named_artist("deezer:o", "Other")]), "artist:Famous");
    }

    #[test]
    fn an_artist_only_an_uploads_service_knows_is_not_weighed_against_a_song() {
        // A channel called "Paint The Town Red" is not one of the record services'
        // artists: nothing they answered says how it stands against Doja Cat's song.
        let channel = Meant { card: Card { id: "https://www.youtube.com/channel/UCpaintthetownred".into(), name: "Paint The Town Red".into(), sub: "YouTube".into(), ..Default::default() }, exact: true, on_record: false };
        let records = vec![rec("deezer:1", "Doja Cat", "deezer:5578942", "Paint The Town Red")];
        let deezer = vec![named_artist("deezer:5578942", "Doja Cat")];
        assert!(!a_song_is_meant("paint the town red", &channel, &records, [&[], &deezer]));
        // The same name as the catalogue's own artist, second there: it is.
        let theirs = Meant { card: named_artist("deezer:1326410", "Paint The Town Red"), exact: true, on_record: true };
        let deezer = vec![named_artist("deezer:5578942", "Doja Cat"), theirs.card.clone()];
        assert!(a_song_is_meant("paint the town red", &theirs, &records, [&[], &deezer]));
    }
}
