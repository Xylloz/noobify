//! A catalogue of records to find the way around by: who made a song, which album it
//! is on, what else is on that album, and which artists sit next to this one. It is
//! Deezer's public catalogue (api.deezer.com), which needs no account and no key.
//! Nothing is played from there: a song found here is `deezer:<id>`, and its audio is
//! matched on YouTube by artist, title and length like a Spotify song's.

use crate::api::{Card, Track};
use serde_json::Value;

/// A song known only from the catalogue.
pub fn is_found(uri: &str) -> bool {
    uri.starts_with("deezer:")
}

use crate::http::encode;

/// One answer from the catalogue, kept for a week: records do not change.
fn get(path: &str) -> Value {
    crate::youtube::kept(&format!("deezer {path}"), 168, |v: &Value| v.is_null() || v.get("error").is_some(), || {
        let Ok(pass) = crate::limits::DEEZER.gate() else { return Value::Null };
        ask(&pass, path)
    })
}

/// One question of the catalogue, with leave to ask: Deezer's gate's. Its "Quota
/// limit exceeded" (error 4: too many questions in a few seconds) closes the gate.
fn ask(pass: &crate::limits::Pass, path: &str) -> Value {
    if cfg!(test) {
        return Value::Null;
    }
    let asked = crate::http::get(&format!("https://api.deezer.com/{path}")).header("User-Agent", crate::http::USER_AGENT).call();
    let v = asked.ok().and_then(|mut r| r.body_mut().read_json().ok()).unwrap_or(Value::Null);
    if quota(&v) {
        pass.refused(None);
    }
    v
}

/// Whether an answer is Deezer's "too many questions".
fn quota(v: &Value) -> bool {
    v["error"]["code"].as_u64() == Some(4)
}

/// Whether the catalogue answers again: its top song, the smallest list it has.
pub(crate) fn probe(pass: &crate::limits::Pass) -> crate::limits::Probe {
    use crate::limits::Probe;
    if cfg!(test) {
        return Probe::NoAnswer;
    }
    // (A refusal is told through the pass.)
    if ask(pass, "chart/0/tracks?limit=1").is_null() { Probe::NoAnswer } else { Probe::Back }
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v["data"].as_array().into_iter().flatten()
}

fn id_of(v: &Value) -> Option<String> {
    v["id"].as_u64().filter(|id| *id > 0).map(|id| format!("deezer:{id}"))
}

/// A song as the catalogue describes it. Songs listed inside an album do not say
/// which album; `album` fills that in.
fn track(v: &Value, album: Option<&Value>) -> Option<Track> {
    let album = album.unwrap_or(&v["album"]);
    let artist = v["artist"]["name"].as_str()?.to_owned();
    let mut credits: Vec<(String, String)> = v["contributors"].as_array().into_iter().flatten().filter_map(|c| Some((c["name"].as_str()?.to_owned(), id_of(c)?))).collect();
    let mut names = Vec::new();
    credits.retain(|c| {
        let name = crate::lyrics::norm(&c.0);
        !names.contains(&name) && { names.push(name); true }
    });
    if credits.is_empty() {
        credits.push((artist.clone(), id_of(&v["artist"]).unwrap_or_default()));
    }
    Some(Track {
        uri: id_of(v)?,
        name: v["title"].as_str()?.to_owned(),
        artists: credits.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", "),
        artist_id: credits[0].1.clone(),
        credits,
        album: album["title"].as_str().unwrap_or_default().to_owned(),
        album_id: id_of(album).unwrap_or_default(),
        art: album["cover_medium"].as_str().map(str::to_owned),
        art_big: album["cover_xl"].as_str().or(album["cover_big"].as_str()).map(str::to_owned),
        duration_ms: v["duration"].as_u64().unwrap_or(0) as u32 * 1000,
        disc: None,
        explicit: v["explicit_lyrics"].as_bool().unwrap_or(false),
        clean: false,
        uploader: String::new(),
        channel: String::new(),
        added_at: 0,
        from: None,
    })
}

fn number(id: &str) -> &str {
    id.trim_start_matches("deezer:")
}

/// The song with this id.
pub fn song(uri: &str) -> Option<Track> {
    track(&get(&format!("track/{}", number(uri))), None)
}

/// A cover to click for a song from the catalogue.
pub fn song_card(t: &Track) -> Card {
    Card { id: t.uri.clone(), name: t.name.clone(), sub: t.artists.clone(), art: t.art_big.clone().or(t.art.clone()), date: String::new(), by: t.credits.clone(), added: 0, explicit: false }
}

/// The addresses of Deezer's grey stand-in for an artist with no picture: one with no
/// name in it ("/images/artist//250x250..."), the name of nothing at all (the MD5 of
/// no bytes), and one it gives some artists that is the same grey picture byte for byte
/// (seen for "Sexy Red", artist 7590532). A stand-in under another name can't be told
/// from a picture by its address.
const NO_PICTURE: [&str; 3] = ["/artist//", "d41d8cd98f00b204e9800998ecf8427e", "4de2f4fb3acfe1812a1082ba1349df51"];

/// An artist's own picture, the first of `sizes` there is; none when it is the grey stand-in.
fn picture(v: &Value, sizes: &[&str]) -> Option<String> {
    sizes.iter().find_map(|k| v[*k].as_str()).filter(|u| !NO_PICTURE.iter().any(|no| u.contains(no))).map(str::to_owned)
}

/// How many follow the artists the catalogue's last answers named (see `api::Fans`).
static FANS: crate::api::Fans = crate::api::Fans::new();

/// How many follow this artist in the catalogue, when one of its answers said.
pub(crate) fn fans(artist: &str) -> Option<u64> {
    FANS.of(artist)
}

/// How many must follow an artist with no picture for a search to show them (see
/// `empty_stub`): under this, a pictureless entry is left out.
pub(crate) const FANS_FOR_NO_PICTURE: u64 = 25;
/// How many must follow an artist with a picture of their own for a search to show them.
pub(crate) const FANS_WITH_PICTURE: u64 = 5;

/// Whether an artist's entry is too little followed for a search to show it: fewer than
/// `FANS_WITH_PICTURE` with a picture of their own, fewer than `FANS_FOR_NO_PICTURE`
/// without. One whose following isn't said (`fans` None) is never left out for it. The
/// catalogue's and Spotify's searches go by this one rule.
pub(crate) fn too_few_fans(fans: Option<u64>, pictured: bool) -> bool {
    fans.is_some_and(|n| n < if pictured { FANS_WITH_PICTURE } else { FANS_FOR_NO_PICTURE })
}

/// An artist's entry with nothing behind it, as the catalogue's search answers with
/// now and then, however many albums it lists (see `too_few_fans`; the grey stand-in,
/// `NO_PICTURE`, is no picture). One the catalogue doesn't say the following of is kept.
fn empty_stub(v: &Value) -> bool {
    too_few_fans(v["nb_fan"].as_u64(), picture(v, &["picture_big", "picture_medium"]).is_some())
}

/// How many releases the artists the catalogue's last answers named have, by id: its
/// `nb_album`, which counts every release (albums, singles and EPs alike), the same
/// list an artist's page shows (see `discography`).
static RELEASES: crate::api::Fans = crate::api::Fans::new();

/// How many releases this artist has in the catalogue, when one of its answers said.
pub(crate) fn releases(artist: &str) -> Option<u64> {
    RELEASES.of(artist)
}

/// Whether the catalogue lists no release at all for an artist (`nb_album` 0). That
/// alone doesn't mean nothing of theirs plays: some such artists have songs all the
/// same (see `search::on_the_records`). One whose count isn't said (`None`) is not
/// taken for none, and one with a single has one release.
pub(crate) fn lists_no_releases(releases: Option<u64>) -> bool {
    releases == Some(0)
}

fn artist_card(v: &Value) -> Option<Card> {
    let id = id_of(v)?;
    if let Some(n) = v["nb_fan"].as_u64() {
        FANS.note(&id, n);
    }
    if let Some(n) = v["nb_album"].as_u64() {
        RELEASES.note(&id, n);
    }
    Some(Card { id, name: v["name"].as_str()?.to_owned(), sub: "Artist".into(), art: picture(v, &["picture_big", "picture_medium"]), by: Vec::new(), date: String::new(), added: 0, explicit: false })
}

fn album_card(v: &Value, by: &str) -> Option<Card> {
    let by = v["artist"]["name"].as_str().unwrap_or(by);
    let named = id_of(&v["artist"]).map(|id| vec![(by.to_owned(), id)]).unwrap_or_default();
    Some(Card { by: named, id: id_of(v)?, name: v["title"].as_str()?.to_owned(), sub: by.to_owned(), art: v["cover_big"].as_str().or(v["cover_medium"].as_str()).map(str::to_owned), date: v["release_date"].as_str().unwrap_or_default().to_owned(), added: 0, explicit: v["explicit_lyrics"].as_bool().unwrap_or(false) })
}

/// The artist of this name, when the catalogue has one that is spelled the same.
pub fn artist(name: &str) -> Option<Card> {
    named(name, &artists_called(name)).into_iter().next()
}

/// What the catalogue answers asked for an artist by this name.
fn artists_called(name: &str) -> Vec<Card> {
    if crate::lyrics::norm(name).len() < 2 {
        return Vec::new();
    }
    list(&get(&format!("search/artist?q={}&limit=5", encode(name)))).filter_map(artist_card).collect()
}

/// Those of `found` that are `name` (case, spaces and marks aside), spelled the same
/// letter for letter first: "Ye" is not "Y.E", and "Earth" is not "Earth, Wind & Fire".
fn named(name: &str, found: &[Card]) -> Vec<Card> {
    let want = crate::lyrics::norm(name);
    if want.len() < 2 {
        return Vec::new();
    }
    let spelled = name.trim().to_lowercase();
    let (mut same, alike): (Vec<Card>, Vec<Card>) = found.iter().filter(|a| crate::lyrics::norm(&a.name) == want).cloned().partition(|a| a.name.trim().to_lowercase() == spelled);
    same.extend(alike);
    same
}

/// The names a credit may mean, the whole of it first: "Earth, Wind & Fire", "Simon &
/// Garfunkel" and "Tyler, The Creator" are each one artist, while "Kid Francescoli,
/// Julia Minkin" is two. So the credit is tried whole, then cut short at each comma or
/// "&" (and the like) from the end back: the lead artist's own name is never broken up
/// while a longer reading of it is left to try. Who it features is not the artist.
pub fn credited(credit: &str) -> Vec<String> {
    let lower = credit.to_lowercase();
    let end = [" feat.", " feat ", " ft.", " ft ", " featuring ", " (feat", " (ft", " [feat"].iter().filter_map(|w| lower.find(w)).min().filter(|at| credit.is_char_boundary(*at)).unwrap_or(credit.len());
    let credit = credit[..end].trim();
    let lower = credit.to_lowercase();
    let mut cuts: Vec<usize> = [",", ";", " & ", " and ", " x ", " + ", " / ", " vs "].iter().flat_map(|sep| lower.match_indices(sep).map(|(at, _)| at)).filter(|at| credit.is_char_boundary(*at)).collect();
    cuts.sort_unstable();
    let mut names = vec![credit.to_owned()];
    for at in cuts.into_iter().rev() {
        let name = credit[..at].trim().to_owned();
        if crate::lyrics::norm(&name).len() > 1 && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The catalogue's artist for whoever a song is credited to, its lead artist when the
/// credit names more than one (see `credited`): an artist named as the credit is, or
/// as the front of it, never one whose name merely starts so. Between artists named
/// the same, the one whose best known songs include `song` (when it is known).
pub fn lead(credit: &str, song: &str) -> Option<Card> {
    leading(credit, song, artists_called, |id| top(id, 25).into_iter().map(|t| t.name).collect())
}

/// `lead`, asking `search` for the artists by a name and `songs` for an artist's best known.
fn leading(credit: &str, song: &str, search: impl Fn(&str) -> Vec<Card>, songs: impl Fn(&str) -> Vec<String>) -> Option<Card> {
    let song = crate::lyrics::norm(song);
    for name in credited(credit) {
        let same = named(&name, &search(&name));
        if same.len() > 1 && !song.is_empty() {
            if let Some(a) = same.iter().take(3).find(|a| songs(&a.id).iter().any(|s| near(&crate::lyrics::norm(s), &song))) {
                return Some(a.clone());
            }
        }
        if let Some(a) = same.into_iter().next() {
            return Some(a);
        }
    }
    None
}

/// Whether two artist names (already `norm`ed) are the same artist: spelled the same,
/// with or without a "the" in front, or as a channel names itself ("snoopdoggtv"). A
/// name inside a longer one is not it: "earth" is not "earthwindfire", and "artist1"
/// is not "artist12" (so not even a slip of the keys counts).
pub fn same_artist(a: &str, b: &str) -> bool {
    fn bare(s: &str) -> &str {
        s.strip_prefix("the").filter(|r| r.len() > 1).unwrap_or(s)
    }
    let channel = |long: &str, short: &str| short.len() > 2 && ["tv", "music", "official", "vevo", "hd"].iter().any(|w| long.strip_suffix(w) == Some(short) || long.strip_prefix(w) == Some(short));
    !a.is_empty() && !b.is_empty() && (a == b || bare(a) == bare(b) || channel(a, b) || channel(b, a))
}

/// Who a song is by, to tell artists apart without asking the catalogue: its lead
/// artist's name boiled down, when the song says who that is (a record, a Spotify
/// song). An upload says only "A, B - Song", which may be one artist or two (see
/// `credited`), so it gives each reading, the whole first.
pub fn by(t: &Track) -> Vec<String> {
    let artist = crate::lyrics::wanted(t).0;
    if t.credits.first().is_some_and(|c| c.0 == artist) {
        return vec![crate::lyrics::norm(&artist)];
    }
    readings(&artist)
}

/// Each reading of a credit (see `credited`), boiled down.
pub fn readings(credit: &str) -> Vec<String> {
    credited(credit).iter().map(|n| crate::lyrics::norm(n)).collect()
}

/// Whether songs by `a` and by `b` (as `by` tells them) are by one artist: the whole
/// of one is the other or a reading of it. Earth's records are not Earth, Wind &
/// Fire's, nor Tyler's Tyler, The Creator's, while an upload "Kid Francescoli, Julia
/// Minkin - Moon" is Kid Francescoli's (and so, with nothing else to go on, an upload
/// "Earth, Wind & Fire - September" may be taken for Earth's).
pub fn one_artist(a: &[String], b: &[String]) -> bool {
    let whole = |x: &[String], y: &[String]| x.first().is_some_and(|w| y.iter().any(|r| same_artist(w, r)));
    whole(a, b) || whole(b, a)
}

/// An artist's best known songs (none when the catalogue could not be asked).
pub fn top(artist: &str, count: usize) -> Vec<Track> {
    try_top(artist, count).unwrap_or_default()
}

/// An artist's best known songs, or None when the catalogue did not answer with a list
/// of them (no answer, offline with none kept, an error such as "too many questions"):
/// a list that is empty is the catalogue's answer, and an artist may have no songs
/// best known (see `top_or_newest`).
pub fn try_top(artist: &str, count: usize) -> Option<Vec<Track>> {
    top_of(&get(&format!("artist/{}/top?limit={count}", number(artist))))
}

/// The best known songs an answer lists, when it lists any: its data a list. (A song of
/// it that can't be read, with no id, title or artist, is left out as `top` always
/// has; a list of only those is an answer with none to list.)
fn top_of(v: &Value) -> Option<Vec<Track>> {
    Some(v["data"].as_array()?.iter().filter_map(|v| track(v, None)).collect())
}

/// The artists whose listeners are this artist's listeners, nearest first.
pub fn related(artist: &str) -> Vec<Card> {
    list(&get(&format!("artist/{}/related?limit=20", number(artist)))).filter_map(artist_card).collect()
}

/// An artist's entry: the name, the picture at its largest, and how many follow them.
pub fn about(artist: &str) -> Option<(String, Option<String>, Option<u64>)> {
    let v = get(&format!("artist/{}", number(artist)));
    let name = v["name"].as_str()?.to_owned();
    // (An artist with no picture is given a grey stand-in: see `NO_PICTURE`.)
    Some((name, picture(&v, &["picture_xl", "picture_big", "picture_medium"]), v["nb_fan"].as_u64().filter(|n| *n > 0)))
}

/// A count with its thousands set apart: 1,234,567.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// An artist's releases as the catalogue files them, each kind newest first: the
/// albums, the singles and EPs, the compilations. Under its name each says when it
/// came out and what it is.
pub fn discography(artist: &str) -> [Vec<Card>; 3] {
    let mut kinds: [Vec<Card>; 3] = Default::default();
    for v in list(&get(&format!("artist/{}/albums?limit=100", number(artist)))) {
        let (kind, what) = match v["record_type"].as_str().unwrap_or_default() {
            "single" => (1, "Single"),
            "ep" => (1, "EP"),
            "compile" | "compilation" => (2, "Compilation"),
            _ => (0, "Album"),
        };
        let Some(mut card) = album_card(v, "") else { continue };
        card.sub = match card.date.get(..4) {
            Some(year) => format!("{year} · {what}"),
            None => what.to_owned(),
        };
        kinds[kind].push(card);
    }
    for cards in &mut kinds {
        cards.sort_by(|a, b| b.date.cmp(&a.date));
        cards.dedup_by(|a, b| crate::lyrics::norm(&a.name) == crate::lyrics::norm(&b.name));
    }
    kinds
}

/// The catalogue's station for an artist: songs by them and by those around them.
pub fn radio(artist: &str) -> Vec<Track> {
    list(&get(&format!("artist/{}/radio", number(artist)))).filter_map(|v| track(v, None)).collect()
}

/// An album: its card and its songs in order.
pub fn album(id: &str) -> Option<(Card, Vec<Track>)> {
    let v = get(&format!("album/{}", number(id)));
    let card = album_card(&v, "")?;
    let tracks = v["tracks"]["data"].as_array()?.iter().filter_map(|t| track(t, Some(&v))).collect();
    Some((card, tracks))
}

/// How many of an artist's releases are looked inside for songs when the catalogue
/// has none of theirs as best known (see `top_or_newest`).
const NEWEST_TRIED: usize = 3;
/// How many songs of the newest release an artist's songs are then, at most.
const NEWEST_SONGS: usize = 10;

/// An artist's songs: `top`, their best known as the catalogue answered (None: it
/// didn't), asked `again` once when it didn't; then `false` with them. When the
/// catalogue answered that there are none, the songs of their newest release that has
/// any to play (see `newest`), `true` with them: they are not their best known. Their
/// releases (`kinds`) are asked for only then. Without an answer at all, none, as ever:
/// no release is asked for, and nothing is said to be their newest release's.
pub fn top_or_newest(top: Option<Vec<Track>>, again: &mut dyn FnMut() -> Option<Vec<Track>>, kinds: &mut dyn FnMut() -> [Vec<Card>; 3], alive: &dyn Fn() -> bool, album: &mut dyn FnMut(&str) -> Vec<Track>) -> (Vec<Track>, bool) {
    match top.or_else(again) {
        Some(top) if !top.is_empty() => (top, false),
        Some(_) => {
            let songs = newest(&kinds(), alive, album);
            let found = !songs.is_empty();
            (songs, found)
        }
        None => (Vec::new(), false),
    }
}

/// The songs of an artist's newest release that has any to play. Their releases
/// (`kinds`: albums, singles and EPs, compilations, as `discography` files them) are
/// looked inside in that order, each kind newest first (one without a date after
/// those with one, those of one date as filed), by `album` (one release's songs, in
/// its order), at most `NEWEST_TRIED` of them, none once `alive` says the songs are no
/// longer wanted. At most `NEWEST_SONGS`, each once (see `youtube::same_song`).
fn newest(kinds: &[Vec<Card>; 3], alive: &dyn Fn() -> bool, album: &mut dyn FnMut(&str) -> Vec<Track>) -> Vec<Track> {
    let mut order: Vec<&Card> = Vec::new();
    for kind in kinds {
        let mut cards: Vec<&Card> = kind.iter().collect();
        // (Newest first; "" is less than any date, so one without comes after.)
        cards.sort_by(|a, b| b.date.cmp(&a.date));
        order.extend(cards);
    }
    for release in order.into_iter().take(NEWEST_TRIED) {
        if !alive() {
            break;
        }
        let mut songs: Vec<Track> = Vec::new();
        for t in album(&release.id) {
            let playable = crate::link::playable(&t.uri) && !crate::lyrics::norm(&t.name).is_empty();
            if songs.len() < NEWEST_SONGS && playable && !songs.iter().any(|o| o.uri == t.uri || crate::youtube::same_song(o, &t)) {
                songs.push(t);
            }
        }
        if !songs.is_empty() {
            return songs;
        }
    }
    Vec::new()
}

/// An artist's best known songs, `count` at most, or when the catalogue answers that
/// there are none, those of their newest release (see `top_or_newest`): what playing
/// the artist plays. Asked once, as ever; without an answer, none.
pub fn songs_of(artist: &str, count: usize) -> Vec<Track> {
    top_or_newest(try_top(artist, count), &mut || None, &mut || discography(artist), &|| true, &mut |id| album(id).map(|a| a.1).unwrap_or_default()).0
}

/// The album a release's title says its song is from: "COUNT UP (from GTAVI: The
/// Album)" is from "GTAVI: The Album". A song put out on its own ahead of its album is
/// often named so, as is its one-song release.
pub fn said_from(title: &str) -> Option<String> {
    // (Looked for in the title itself, its letters as they are: a lowercased copy can
    // be longer or shorter, and its places not the title's.)
    let bytes = title.as_bytes();
    let (at, close) = [("(from ", ')'), ("[from ", ']')].iter().find_map(|(open, close)| bytes.windows(open.len()).position(|w| w.eq_ignore_ascii_case(open.as_bytes())).map(|at| (at + open.len(), *close)))?;
    let rest = title.get(at..)?;
    let from = rest.split(close).next()?.trim().trim_matches(|c| c == '"' || c == '\'' || c == '\u{201c}' || c == '\u{201d}').trim();
    (crate::lyrics::norm(from).len() > 1).then(|| from.to_owned())
}

/// Whether an album is a one-song release of `song`: named after it (brackets aside,
/// as "COUNT UP (from GTAVI: The Album)" is after "COUNT UP"), or saying which album
/// the song is from.
pub fn is_single_of(album: &str, song: &str) -> bool {
    said_from(album).is_some() || crate::lyrics::norm(album) == crate::lyrics::norm(song)
}

/// Of `found` (a search's songs), `song` by `artist` on an album of more than itself:
/// none of its one-song releases (see `is_single_of`). First the album named `from`
/// (its name holding the other's, letters and digits alone); then one that shares a
/// word of it, or its initials ("GTAVI" for "Grand Theft Auto VI: The Album"); then
/// any but a compilation (see `COMPILATIONS`); then a compilation. Alike, the first as
/// found.
pub fn on_its_album(song: &str, artist: &str, from: &str, found: &[Track]) -> Option<Track> {
    let want = crate::lyrics::norm(song);
    let lead = credited(artist).last().map(|n| crate::lyrics::norm(n)).unwrap_or_default();
    if want.is_empty() || lead.is_empty() {
        return None;
    }
    let by = |t: &Track| t.credits.iter().map(|c| crate::lyrics::norm(&c.0)).chain([crate::lyrics::norm(&t.artists)]).any(|c| same_artist(&c, &lead) || c.starts_with(&lead));
    let copies: Vec<&Track> = found.iter().filter(|t| crate::lyrics::norm(&t.name) == want && !t.album_id.is_empty() && !is_single_of(&t.album, song) && by(t)).collect();
    let from_words = words(from);
    let from = crate::lyrics::norm(from);
    let rank = |t: &Track| {
        let album = crate::lyrics::norm(&t.album);
        let lower = t.album.to_lowercase();
        if from.len() > 2 && album.len() > 2 && (album.contains(&from) || from.contains(&album)) {
            0
        } else if shares_a_word(&from_words, &t.album) {
            1
        } else if !COMPILATIONS.iter().any(|c| lower.contains(c)) {
            2
        } else {
            3
        }
    };
    copies.iter().enumerate().min_by_key(|(i, t)| (rank(t), *i)).map(|(_, t)| (*t).clone())
}

/// What an album of many artists' songs is called: never the album a song is from.
const COMPILATIONS: [&str; 8] = ["hits", "best of", "compilation", "various", "greatest", "anthology", "collection", "playlist"];

/// The words of a name that say which it is: lowercase, letters and digits alone, three
/// or more, and none that any album's name may have.
fn words(name: &str) -> Vec<String> {
    const ANY: [&str; 7] = ["the", "album", "and", "from", "edition", "deluxe", "version"];
    name.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).filter(|w| w.chars().count() >= 3 && !ANY.contains(&w.as_str())).collect()
}

/// Whether `album` has one of `from`'s words, or one of them is its initials ("gtavi":
/// Grand Theft Auto VI, a number such as "VI" or "2" whole).
fn shares_a_word(from: &[String], album: &str) -> bool {
    let own = words(album);
    let initials: String = album
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .map(|w| if w.chars().all(|c| "ivxlcdm".contains(c)) || w.chars().all(|c| c.is_ascii_digit()) { w } else { w.chars().next().map(String::from).unwrap_or_default() })
        .collect();
    from.iter().any(|w| own.contains(w) || initials.contains(w.as_str()))
}

/// The catalogue's albums for a search, best first (one request).
pub fn albums_found(query: &str) -> Vec<Card> {
    list(&get(&format!("search/album?q={}&limit=8", encode(query)))).filter_map(|v| album_card(v, "")).collect()
}

/// The covers the catalogue's playlists for a search are shown by, best first, each
/// with its playlist's name (one request, kept as every answer is: a week). Only a
/// playlist shown by a record's cover: one with a picture of its maker's own may show
/// anything.
pub fn list_covers(query: &str) -> Vec<(String, String)> {
    list_covers_of(&get(&list_covers_path(query)))
}

fn list_covers_path(query: &str) -> String {
    format!("search/playlist?q={}&limit=25", encode(query))
}

/// For a test: the catalogue's answer to `list_covers(query)` is `answer`, as if it
/// had been asked and kept (in the test's own run).
#[cfg(test)]
pub(crate) fn list_covers_answered(query: &str, answer: Value) {
    crate::youtube::kept_anew(&format!("deezer {}", list_covers_path(query)), |_: &Value| false, || answer);
}

fn list_covers_of(v: &Value) -> Vec<(String, String)> {
    list(v).filter(|l| l["picture_type"].as_str() == Some("cover")).filter_map(|l| Some((l["title"].as_str()?.to_owned(), l["picture_medium"].as_str().filter(|p| is_cover(p))?.to_owned()))).collect()
}

/// Whether a picture's address is a cover to show: an https one, and not the grey
/// square the catalogue gives for a record with no cover (no name where the picture's
/// would be, or the name of nothing: the MD5 of no bytes).
fn is_cover(picture: &str) -> bool {
    picture.starts_with("https://") && !picture.contains("/images/cover//") && !picture.contains(NO_COVER)
}

/// What the catalogue names the picture of a record that has none: the MD5 of nothing.
const NO_COVER: &str = "d41d8cd98f00b204e9800998ecf8427e";

/// The catalogue's songs for a search, as it gives them (one request).
pub fn songs_found(query: &str) -> Vec<Track> {
    list(&get(&format!("search?q={}&limit=10", encode(query)))).filter_map(|v| track(v, None)).collect()
}

/// The catalogue's record of a song known by artist and title: which album it is on,
/// its cover and its length.
pub fn find(artist: &str, title: &str) -> Option<Track> {
    find_answered(artist, title).flatten()
}

/// `find`, telling "the catalogue has no such song" (`Some(None)`) from "it couldn't
/// be asked or didn't answer" (`None`: offline, or Deezer holding noobify off), which
/// is never to be taken as not found.
pub fn find_answered(artist: &str, title: &str) -> Option<Option<Track>> {
    let (want_artist, want_title) = (crate::lyrics::norm(artist), crate::lyrics::norm(title));
    if want_artist.is_empty() || want_title.is_empty() {
        return Some(None);
    }
    let found = get(&format!("search?q={}&limit=8", encode(&format!("{artist} {title}"))));
    if found.is_null() || found.get("error").is_some() {
        return None;
    }
    let fits = |a: &str, b: &str| a == b || (a.len() > 3 && b.len() > 3 && (a.contains(b) || b.contains(a)));
    let songs: Vec<Track> = list(&found).filter_map(|v| track(v, None)).filter(|t| fits(&crate::lyrics::norm(&t.name), &want_title)).collect();
    Some(by_credit(artist, songs))
}

/// The first of `songs` credited to `credit` read whole, else to the lead artist of
/// it (see `credited`): "Earth" is not "Earth, Wind & Fire", but "Kid Francescoli,
/// Julia Minkin" is sung by Kid Francescoli.
fn by_credit(credit: &str, songs: Vec<Track>) -> Option<Track> {
    let by = |t: &Track| -> Vec<String> { t.credits.iter().map(|c| crate::lyrics::norm(&c.0)).chain([crate::lyrics::norm(&t.artists)]).collect() };
    credited(credit).iter().map(|n| crate::lyrics::norm(n)).find_map(|name| songs.iter().find(|t| by(t).iter().any(|c| same_artist(c, &name))).cloned())
}

/// The songs that answer a search, best first. The catalogue's own order puts a parody
/// or a cover with the searched words in its title beside the song itself, so each is
/// weighed again by how well the searched words fill its title and its artist's name:
/// "humble" fills Kendrick Lamar's "HUMBLE." but only a quarter of "Humble (Kendrick
/// Lamar parody)", and "redbone" fills both Childish Gambino's song and the band's name.
/// What is in brackets or after a dash ("Remastered 2011", "Single Version") is not
/// part of the title for this. Between songs that fit alike, the more played comes
/// first, which counts about as much as a word: an unknown band named "White" with a
/// song "Ferrari" does not come before Frank Ocean's "White Ferrari". Copies come
/// after (see `COPIES`). A song missing some of the words stays out when others have
/// them all.
/// `found` is each song with the catalogue's measure of how played it is.
/// Words that mark a song as a copy of another (see `answering`).
const COPIES: [&str; 16] = ["piano", "arrangement", "cover", "sped up", "sped now", "slowed", "reverb", "nightcore", "karaoke", "instrumental", "tribute", "lullaby", "made famous", "originally performed", "tiktok", "8d"];

fn answering(query: &str, found: Vec<(Track, u64)>) -> Vec<Track> {
    let words: Vec<String> = query.split_whitespace().map(crate::lyrics::norm).filter(|w| !w.is_empty()).collect();
    let words_of = |s: &str| -> Vec<String> { s.split_whitespace().map(crate::lyrics::norm).filter(|w| !w.is_empty()).collect() };
    // The share of `of`'s words that were searched.
    let fill = |of: &[String]| if of.is_empty() { 0.0 } else { of.iter().filter(|w| words.contains(w)).count() as f32 / of.len() as f32 };
    let mut scored: Vec<(f32, bool, Track)> = found
        .into_iter()
        .map(|(t, rank)| {
            let (by, title) = (crate::lyrics::norm(&t.artists), crate::lyrics::norm(&t.name));
            // (Words typed a little wrong count, and so does the album the song is on:
            // "iceman" finds the songs of Drake's ICEMAN, not only songs named so.)
            let album = crate::lyrics::norm(&t.album);
            let has = |w: &String| by.contains(w.as_str()) || title.contains(w.as_str()) || album.contains(w.as_str()) || [&by, &title, &album].iter().any(|s| near(w, s));
            let whole = words.iter().all(has);
            let bare = t.name.split(['(', '[']).next().unwrap_or_default().split(" - ").next().unwrap_or_default();
            let lead = t.artists.split([',', '&']).next().unwrap_or_default();
            // A copy of a song (a piano arrangement, a sped-up or karaoke version, a
            // cover) has its words just as fully; it is not what was meant.
            let both = format!(" {} {} ", t.name, t.artists).to_lowercase();
            let copy = COPIES.iter().any(|w| both.contains(w));
            let score = fill(&words_of(bare)) + fill(&words_of(lead)) + (rank as f32 / 1_000_000.0).min(1.0) - if copy { 0.8 } else { 0.0 };
            (score, whole, t)
        })
        .collect();
    if scored.iter().any(|(_, whole, _)| *whole) {
        scored.retain(|(_, whole, _)| *whole);
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, _, t)| t).take(12).collect()
}

/// Whether two words (already `norm`ed) are the same word typed a little wrong: a
/// letter missing, extra, changed or two swapped ("icemans", "iceamn" for "iceman"),
/// and two such slips in a long word. Short words must be spelled right: "ice" is not
/// "ace".
pub fn near(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let shorter = a.len().min(b.len());
    let allowed = if shorter < 4 { 0 } else if shorter < 8 { 1 } else { 2 };
    if allowed == 0 || a.len().abs_diff(b.len()) > allowed {
        return false;
    }
    // Edits between them, a swap of two letters side by side counting as one.
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        d[i][0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()] <= allowed
}

/// The album a search is for, when it names one: "iceman", "drake iceman", "icemans"
/// or "ice man" all mean Drake's ICEMAN. What's left of the search once the album's
/// artist is taken out of it must be the album's title (spaces, case and what is in
/// brackets aside), give or take a slip of the keys. `albums` is best first, as found.
pub fn meant_album<'a>(query: &str, albums: &'a [Card]) -> Option<&'a Card> {
    let words: Vec<String> = query.split_whitespace().map(crate::lyrics::norm).filter(|w| !w.is_empty()).collect();
    albums.iter().find(|a| {
        let by: Vec<String> = a.sub.split([',', '&']).flat_map(str::split_whitespace).map(crate::lyrics::norm).filter(|w| !w.is_empty()).collect();
        let rest: String = words.iter().filter(|w| !by.iter().any(|b| near(w, b))).map(String::as_str).collect();
        // (Or the artist's name typed whole, "drake" in "drakeiceman".)
        let title = crate::lyrics::norm(&a.name);
        !rest.is_empty() && !title.is_empty() && (near(&rest, &title) || near(&words.concat(), &format!("{}{title}", by.concat())))
    })
}

/// An album's songs, the most played first.
pub fn album_songs(id: &str) -> Vec<Track> {
    let v = get(&format!("album/{}", number(id)));
    let mut songs: Vec<(u64, Track)> = list(&v["tracks"]).filter_map(|t| Some((t["rank"].as_u64().unwrap_or(0), track(t, Some(&v))?))).collect();
    songs.sort_by(|a, b| b.0.cmp(&a.0));
    songs.into_iter().map(|(_, t)| t).collect()
}

/// The artists of a search's answer, without the entries that have nothing behind
/// them (see `empty_stub`).
pub(crate) fn found_artists(v: &Value) -> Vec<Card> {
    list(v).filter(|a| !empty_stub(a)).filter_map(artist_card).collect()
}

/// What the catalogue has for a search: songs, albums and artists.
pub fn search(query: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
    let q = encode(query);
    crate::pool::scope(|s| {
        let songs = s.spawn(|| answering(query, list(&get(&format!("search?q={q}&limit=25"))).filter_map(|v| Some((track(v, None)?, v["rank"].as_u64().unwrap_or(0)))).collect()));
        let albums = s.spawn(|| albums_found(query));
        let artists = s.spawn(|| found_artists(&get(&format!("search/artist?q={q}&limit=6"))));
        (songs.join().unwrap_or_default(), albums.join().unwrap_or_default(), artists.join().unwrap_or_default())
    })
}

/// The song as the catalogue has it, when it has it, and its artist's id there.
fn placed(cur: &Track) -> (Option<Track>, Option<String>) {
    let (name, title, sure) = crate::lyrics::wanted(cur);
    let known = if is_found(&cur.uri) { Some(cur.clone()) } else if sure { find(&name, &title) } else { None };
    let who = match &known {
        Some(t) if !t.artist_id.is_empty() => Some(t.artist_id.clone()),
        // Uploads are titled either way round: "Artist - Song" or "Song - Artist"; and
        // a record known only by its name (as a radio card tells it) has its artist found so.
        _ => crate::dig::subject(cur).and_then(|credit| lead(&credit, &title)).or_else(|| lead(&title, &name)).map(|c| c.id),
    };
    (known, who.filter(|id| !id.is_empty()))
}

/// The catalogue's station for the artist of this song, wherever the song is from.
pub fn station_of(cur: &Track) -> Vec<Track> {
    placed(cur).1.map(|who| radio(&who)).unwrap_or_default()
}

/// More by the artist of `cur` (songs of the same album first, then their best known),
/// and songs by the artists next to them: two each from the nearest, never their one
/// big hit, moving along with `turn` so a long listen does not hear the same ones again.
pub fn around(cur: &Track, turn: usize) -> (Vec<Track>, Vec<Track>) {
    let (known, who) = placed(cur);
    let Some(who) = who else { return (Vec::new(), Vec::new()) };
    let near = related(&who);
    let from = if near.is_empty() { 0 } else { (turn % 4) * 2 % near.len() };
    let chosen: Vec<&Card> = (0..near.len().min(6)).map(|k| &near[(from + k) % near.len()]).collect();
    crate::pool::scope(|s| {
        let own = s.spawn(|| {
            let mut own: Vec<Track> = known.as_ref().and_then(|t| album(&t.album_id)).map(|a| a.1).unwrap_or_default();
            // From where the song sits on the album onwards, then round to the start.
            if let Some(at) = known.as_ref().and_then(|k| own.iter().position(|t| t.uri == k.uri)) {
                own.rotate_left(at + 1);
                own.pop();
            }
            let mut best = top(&who, 20);
            if !best.is_empty() {
                let by = turn % best.len();
                best.rotate_left(by);
            }
            // One from the album, one of the best known, and so on.
            let mut mixed = Vec::new();
            let (mut a, mut b) = (own.into_iter(), best.into_iter());
            loop {
                let (x, y) = (a.next(), b.next());
                if x.is_none() && y.is_none() {
                    break;
                }
                mixed.extend(x.into_iter().chain(y));
            }
            let mut seen = Vec::new();
            mixed.retain(|t| {
                let key = crate::lyrics::norm(&t.name);
                !seen.contains(&key) && { seen.push(key); true }
            });
            mixed
        });
        let jobs: Vec<_> = chosen.iter().map(|c| s.spawn(move || top(&c.id, 10).into_iter().skip(1 + turn % 4).take(2).collect::<Vec<_>>())).collect();
        let found: Vec<Vec<Track>> = jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect();
        // One from each neighbour in turn, nearest first, then their second songs.
        let adjacent = (0..2).flat_map(|n| found.iter().filter_map(move |songs| songs.get(n).cloned())).collect();
        (own.join().unwrap_or_default(), adjacent)
    })
}

#[cfg(test)]
mod tests {

    /// The covers a search's playlists are shown by: a record's cover only (a picture
    /// of its maker's own may show anything), each with its playlist's name, in the
    /// order given; a playlist without a name or a picture is passed over.
    #[test]
    fn playlists_covers_are_records_covers_only() {
        let v = serde_json::json!({"data": [
            {"title": "Zamrock", "picture_medium": "https://covers.test/a.jpg", "picture_type": "cover"},
            {"title": "zam rock", "picture_medium": "https://covers.test/own.jpg", "picture_type": "playlist"},
            {"title": "Zamrock 70s", "picture_medium": "", "picture_type": "cover"},
            {"picture_medium": "https://covers.test/unnamed.jpg", "picture_type": "cover"},
            {"title": "Welcome to Zamrock", "picture_medium": "https://covers.test/b.jpg", "picture_type": "cover"},
        ]});
        assert_eq!(super::list_covers_of(&v), [("Zamrock".to_owned(), "https://covers.test/a.jpg".to_owned()), ("Welcome to Zamrock".to_owned(), "https://covers.test/b.jpg".to_owned())]);
        assert!(super::list_covers_of(&serde_json::Value::Null).is_empty() && super::list_covers_of(&serde_json::json!({"error": {"code": 4}})).is_empty());
        // Only an https address, and never the square the catalogue shows for no cover.
        let odd = |picture: &str| serde_json::json!({"data": [{"title": "Zamrock", "picture_medium": picture, "picture_type": "cover"}]});
        for none in ["http://covers.test/a.jpg", "file:///C:/covers/a.jpg", "//covers.test/a.jpg", "covers.test/a.jpg", "https://cdn.test/images/cover//250x250-000000-80-0-0.jpg", "https://cdn.test/images/cover/d41d8cd98f00b204e9800998ecf8427e/250x250-000000-80-0-0.jpg"] {
            assert!(super::list_covers_of(&odd(none)).is_empty(), "{none}");
        }
        assert_eq!(super::list_covers_of(&odd("https://cdn.test/images/cover/5cbfd346a1354b8e5471459eaaa6a48e/250x250-000000-80-0-0.jpg")).len(), 1);
        // One request, of the catalogue's search for playlists.
        assert_eq!(super::list_covers_path("Boom bap"), "search/playlist?q=Boom%20bap&limit=25");
    }
    fn copy(name: &str, artists: &str, album: &str, album_id: &str) -> Track {
        Track { uri: format!("deezer:{album_id}{name}"), name: name.into(), artists: artists.into(), album: album.into(), album_id: album_id.into(), ..Default::default() }
    }

    /// Deezer marks an explicit song and album with `explicit_lyrics`, as its search,
    /// its albums and their song lists answer (its clean edit of "HUMBLE." is `false`).
    #[test]
    fn deezer_says_which_songs_and_albums_are_explicit() {
        let song = |explicit: serde_json::Value| {
            let v = serde_json::json!({ "id": 350171311, "title": "HUMBLE.", "duration": 177, "explicit_lyrics": explicit, "explicit_content_lyrics": 1, "artist": { "id": 525046, "name": "Kendrick Lamar" }, "album": { "id": 40569221, "title": "DAMN." } });
            super::track(&v, None).unwrap()
        };
        assert!(song(true.into()).explicit);
        assert!(!song(false.into()).explicit);
        assert!(!song(serde_json::Value::Null).explicit);
        let album = |explicit: bool| super::album_card(&serde_json::json!({ "id": 40569221, "title": "DAMN.", "explicit_lyrics": explicit, "artist": { "id": 525046, "name": "Kendrick Lamar" } }), "").unwrap();
        assert!(album(true).explicit);
        assert!(!album(false).explicit);
    }

    #[test]
    fn a_title_says_which_album_its_song_is_from() {
        assert_eq!(super::said_from("COUNT UP (from GTAVI: The Album)").as_deref(), Some("GTAVI: The Album"));
        assert_eq!(super::said_from("Song [From \"The Movie\"]").as_deref(), Some("The Movie"));
        assert_eq!(super::said_from("Song (From \u{201c}Show\u{201d}) - Remix").as_deref(), Some("Show"));
        // (A title whose letters lowercase to more or fewer bytes, before or in it.)
        assert_eq!(super::said_from("İİİ ẞong (FROM Straße İ)").as_deref(), Some("Straße İ"));
        assert_eq!(super::said_from("Ⱥ (from Ⱥlbum)").as_deref(), Some("Ⱥlbum"));
        for none in ["COUNT UP", "Far From Home", "Song (feat. From)", "Song (from )", "from me (to you)"] {
            assert_eq!(super::said_from(none), None, "{none}");
        }
        assert!(super::is_single_of("COUNT UP (from GTAVI: The Album)", "COUNT UP (from GTAVI: The Album)"));
        assert!(super::is_single_of("Count Up", "COUNT UP"));
        assert!(!super::is_single_of("Grand Theft Auto VI: The Album", "COUNT UP"));
    }

    // As Deezer answered "Gunna COUNT UP" (2026-11-27), the copies of the song, the
    // one-song release among them, and a song of the same name by someone else.
    #[test]
    fn a_song_put_out_ahead_of_its_album_opens_the_album() {
        let found = [
            copy("COUNT UP (from GTAVI: The Album)", "Gunna", "COUNT UP (from GTAVI: The Album)", "1148544241"),
            copy("Count Up (feat. Manning Allor)", "RewindRaps", "You Gunna Help Us Out 3", "1122758892"),
            copy("COUNT UP", "Gunna", "Grand Theft Auto VI: The Album", "1119883012"),
            copy("COUNT UP", "Gunna", "Grand Theft Auto VI: The Album (Deluxe Edition)", "1152002071"),
        ];
        let on = |from: &str| super::on_its_album("COUNT UP (from GTAVI: The Album)", "Gunna, Grand Theft Auto VI", from, &found).map(|t| t.album_id);
        assert_eq!(on("GTAVI: The Album").as_deref(), Some("1119883012"));
        assert_eq!(on("").as_deref(), Some("1119883012"));
        // The album named, when the search has it later.
        let named = [found[3].clone(), copy("COUNT UP", "Gunna", "Some Compilation", "9"), found[2].clone()];
        assert_eq!(super::on_its_album("COUNT UP", "Gunna", "Grand Theft Auto VI: The Album (Deluxe Edition)", &named).map(|t| t.album_id).as_deref(), Some("1152002071"));
        // An album named but under a short name of it, after a compilation as found: the album.
        let compiled = [copy("COUNT UP", "Gunna", "Rap Hits 2026", "7"), copy("COUNT UP", "Gunna", "Summer Playlist", "8"), found[2].clone()];
        assert_eq!(on("GTAVI: The Album").as_deref(), Some("1119883012"));
        let pick = |from: &str| super::on_its_album("COUNT UP", "Gunna", from, &compiled).map(|t| t.album_id);
        assert_eq!(pick("GTAVI: The Album").as_deref(), Some("1119883012"));
        // (Naming nothing, still not a compilation; only a compilation, that.)
        assert_eq!(pick("").as_deref(), Some("1119883012"));
        assert_eq!(super::on_its_album("COUNT UP", "Gunna", "", &compiled[..1]).map(|t| t.album_id).as_deref(), Some("7"));
        // A name too short to say anything names nothing.
        let short = [copy("COUNT UP", "Gunna", "Rap Hits 2026", "7"), copy("COUNT UP", "Gunna", "VI", "6")];
        assert_eq!(super::on_its_album("COUNT UP", "Gunna", "Something Else Entirely", &short).map(|t| t.album_id).as_deref(), Some("6"));
        let tiny = [copy("COUNT UP", "Gunna", "A", "1"), copy("COUNT UP", "Gunna", "Grand Theft Auto VI: The Album", "2")];
        assert_eq!(super::on_its_album("COUNT UP", "Gunna", "GTAVI A Side", &tiny).map(|t| t.album_id).as_deref(), Some("2"));
        // Only its one-song release, or another's song: none.
        assert!(super::on_its_album("COUNT UP", "Gunna", "", &found[..2]).is_none());
        assert!(super::on_its_album("COUNT UP", "Someone Else", "", &found).is_none());
    }

    use super::*;

    #[test]
    fn the_artists_own_song_answers_before_a_parody_of_it() {
        let song = |name: &str, by: &str| Track { name: name.into(), artists: by.into(), ..Default::default() };
        let found = vec![
            (song("\"HUMBLE\" Parody of Kendrick Lamar", "The Key of Awesome"), 900_000),
            (song("HUMBLE.", "Kendrick Lamar"), 800_000),
            (song("Humble Pie", "Somebody"), 999_999),
        ];
        let order: Vec<String> = answering("kendrick lamar humble", found).into_iter().map(|t| t.artists).collect();
        assert_eq!(order, ["Kendrick Lamar", "The Key of Awesome"]);
    }

    #[test]
    fn a_song_titled_like_the_search_is_not_buried_under_a_band_named_like_it() {
        let song = |name: &str, by: &str| Track { name: name.into(), artists: by.into(), ..Default::default() };
        let found = vec![
            (song("Come and Get Your Love (Single Version)", "Redbone"), 700_000),
            (song("The Witch Queen of New Orleans", "Redbone"), 400_000),
            (song("Wovoka", "Redbone"), 200_000),
            (song("Redbone (Acoustic)", "The Lullabeats"), 300_000),
            (song("Redbone", "Childish Gambino"), 900_000),
        ];
        let order: Vec<String> = answering("redbone", found).into_iter().map(|t| t.name).collect();
        assert_eq!(order[0], "Redbone");
        assert_eq!(order[1], "Come and Get Your Love (Single Version)");
    }

    #[test]
    fn a_slip_of_the_keys_is_the_same_word() {
        for typed in ["icemans", "iceamn", "icemen", "iceman"] {
            assert!(near(typed, "iceman"), "{typed}");
        }
        for other in ["ice", "icemanfreestyle", "batman"] {
            assert!(!near(other, "iceman"), "{other}");
        }
        assert!(!near("ace", "ice"), "short words must be spelled right");
    }

    #[test]
    fn a_search_for_an_album_finds_it_however_it_is_typed() {
        let album = |name: &str, by: &str| Card { id: format!("{name}|{by}"), name: name.into(), sub: by.into(), ..Default::default() };
        let found = [album("ICEMAN FREESTYLE", "Central Cee"), album("ICEMAN", "Drake"), album("Iceman", "Albert Collins")];
        for q in ["iceman", "Icemans", "ice man", "drake iceman", "iceman drake", "drake icemans", "iceamn"] {
            let meant = meant_album(q, &found).map(|a| a.id.as_str());
            assert_eq!(meant, Some("ICEMAN|Drake"), "{q}");
        }
        assert_eq!(meant_album("albert collins iceman", &found).map(|a| a.sub.as_str()), Some("Albert Collins"));
        assert!(meant_album("make them know", &found).is_none(), "a song's name is not an album");
    }

    #[test]
    fn songs_on_the_album_searched_for_answer_it() {
        let song = |name: &str, by: &str, album: &str| Track { name: name.into(), artists: by.into(), album: album.into(), ..Default::default() };
        let found = vec![(song("Make Them Know", "Drake", "ICEMAN"), 900_000), (song("Iceman", "Albert Collins", "Iceman"), 400_000), (song("Something Else", "Nobody", "Other"), 999_999)];
        let names: Vec<String> = answering("icemans", found).into_iter().map(|t| t.name).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Make Them Know".to_owned()));
    }

    /// A catalogue that answers any search with these artists, as Deezer answers
    /// "Earth, Wind & Fire" with Earth among them; `songs` are each one's best known.
    fn leads(credit: &str, song: &str, artists: &[(&str, &str)], songs: &[(&str, &[&str])]) -> Option<String> {
        let cards: Vec<Card> = artists.iter().map(|(id, name)| Card { id: (*id).into(), name: (*name).into(), ..Default::default() }).collect();
        let found = leading(credit, song, |_| cards.clone(), |id| songs.iter().find(|s| s.0 == id).map(|s| s.1.iter().map(|n| (*n).to_owned()).collect()).unwrap_or_default());
        found.map(|c| c.id)
    }

    #[test]
    fn a_name_with_a_comma_in_it_is_one_artist() {
        let all = [("earth", "Earth"), ("ewf", "Earth, Wind & Fire"), ("sg", "Simon & Garfunkel"), ("simon", "Paul Simon"), ("csny", "Crosby, Stills, Nash & Young"), ("crosby", "David Crosby"), ("tyler", "Tyler, The Creator"), ("kid", "Kid Francescoli"), ("julia", "Julia Minkin")];
        assert_eq!(leads("Earth, Wind & Fire", "September", &all, &[]).as_deref(), Some("ewf"));
        assert_eq!(leads("Earth", "Even Hell Has Its Heroes", &all, &[]).as_deref(), Some("earth"));
        assert_eq!(leads("Simon & Garfunkel", "The Boxer", &all, &[]).as_deref(), Some("sg"));
        assert_eq!(leads("Crosby, Stills, Nash & Young", "Ohio", &all, &[]).as_deref(), Some("csny"));
        assert_eq!(leads("Tyler, The Creator feat. Kali Uchis", "See You Again", &all, &[]).as_deref(), Some("tyler"));
        // Two artists credited: the first of them.
        assert_eq!(leads("Kid Francescoli, Julia Minkin", "Moon", &all, &[]).as_deref(), Some("kid"));
        // A name only starting like the credit is not it.
        assert_eq!(leads("Earth, Wind & Fire", "September", &[("ewfb", "Earth Wind and Fire Tribute Band")], &[]), None);
    }

    #[test]
    fn the_names_a_credit_may_mean_are_longest_first() {
        assert_eq!(credited("Earth, Wind & Fire"), ["Earth, Wind & Fire", "Earth, Wind", "Earth"]);
        assert_eq!(credited("Kid Francescoli, Julia Minkin"), ["Kid Francescoli, Julia Minkin", "Kid Francescoli"]);
        assert_eq!(credited("Aaliyah feat. DMX"), ["Aaliyah"]);
        assert_eq!(credited("Simon & Garfunkel"), ["Simon & Garfunkel", "Simon"]);
    }

    #[test]
    fn between_artists_of_one_name_the_one_who_made_the_song() {
        let two = [("a", "Nirvana"), ("b", "Nirvana")];
        let songs: [(&str, &[&str]); 2] = [("a", &["Rainbow Chaser"]), ("b", &["Smells Like Teen Spirit", "Come As You Are (Remastered)"])];
        assert_eq!(leads("Nirvana", "Come As You Are", &two, &songs).as_deref(), Some("b"));
        assert_eq!(leads("Nirvana", "Rainbow Chaser", &two, &songs).as_deref(), Some("a"));
        assert_eq!(leads("Nirvana", "", &two, &songs).as_deref(), Some("a"), "nothing to tell them by: the first");
    }

    #[test]
    fn a_song_is_matched_to_its_whole_credit() {
        let song = |id: &str, by: &str| Track { uri: id.into(), name: "September".into(), artists: by.into(), credits: vec![(by.into(), String::new())], ..Default::default() };
        let found = vec![song("drone", "Earth"), song("funk", "Earth, Wind & Fire")];
        assert_eq!(by_credit("Earth, Wind & Fire", found.clone()).map(|t| t.uri).as_deref(), Some("funk"));
        assert_eq!(by_credit("Earth", found).map(|t| t.uri).as_deref(), Some("drone"));
        let duet = vec![Track { uri: "moon".into(), artists: "Kid Francescoli".into(), credits: vec![("Kid Francescoli".into(), String::new())], ..Default::default() }];
        assert_eq!(by_credit("Kid Francescoli, Julia Minkin", duet).map(|t| t.uri).as_deref(), Some("moon"));
        assert!(!same_artist("earth", "earthwindfire"));
        assert!(same_artist("beatles", "thebeatles"));
    }

    #[test]
    fn artists_are_told_apart_by_their_whole_names() {
        let record = |by: &str| Track { uri: "deezer:1".into(), name: "Song".into(), artists: by.into(), credits: vec![(by.into(), "deezer:2".into())], ..Default::default() };
        let upload = |title: &str| Track { uri: "youtube:abc".into(), name: title.into(), artists: "Some Channel".into(), ..Default::default() };
        let one = |a: &Track, b: &Track| one_artist(&by(a), &by(b));
        assert!(!one(&record("Earth"), &record("Earth, Wind & Fire")));
        assert!(!one(&upload("Earth - Even Hell Has Its Heroes"), &record("Earth, Wind & Fire")));
        assert!(one(&upload("Earth, Wind & Fire - September"), &record("Earth, Wind & Fire")));
        assert!(!one(&record("Tyler"), &record("Tyler, The Creator")));
        assert!(one(&upload("Tyler, The Creator - EARFQUAKE"), &record("Tyler, The Creator")));
        assert!(!one(&record("Simon & Garfunkel"), &record("Paul Simon")));
        // Two artists credited: the song is the first one's.
        assert!(one(&upload("Kid Francescoli, Julia Minkin - Moon"), &record("Kid Francescoli")));
        assert!(!one(&upload("Kid Francescoli, Julia Minkin - Moon"), &record("Julia")));
        // A channel named after the artist is them.
        assert!(same_artist("snoopdoggtv", "snoopdogg"));
        assert!(!same_artist("", ""));
    }

    #[test]
    fn a_remaster_is_still_the_song_and_leads_its_covers() {
        let song = |name: &str, by: &str| Track { name: name.into(), artists: by.into(), ..Default::default() };
        let found = vec![(song("Bohemian Rhapsody", "Pentatonix"), 500_000), (song("Bohemian Rhapsody - Remastered 2011", "Queen"), 950_000)];
        let order: Vec<String> = answering("bohemian rhapsody", found).into_iter().map(|t| t.artists).collect();
        assert_eq!(order, ["Queen", "Pentatonix"]);
    }

    fn entry(id: u64, name: &str, albums: u64, fans: u64, picture: &str) -> serde_json::Value {
        serde_json::json!({"id": id, "name": name, "nb_album": albums, "nb_fan": fans, "picture_medium": format!("https://cdn-images.dzcdn.net/images/artist/{picture}/250x250-000000-80-0-0.jpg"), "picture_big": format!("https://cdn-images.dzcdn.net/images/artist/{picture}/500x500-000000-80-0-0.jpg"), "type": "artist"})
    }

    #[test]
    fn dead_stub_artists_are_left_out_of_a_search() {
        let found = serde_json::json!({"data": [
            entry(9_000_001, "Sexyy Red", 80, 80_865, "5b4a7d84536a2f0edde7eca15469057d"),
            // Nothing behind them: the grey stand-in under each of its names, and next to
            // nobody following. The third is the entry as Deezer gave it for "sexy red":
            // two albums, three fans, the stand-in under a name of its own.
            entry(9_000_002, "Nobody Here", 0, 0, ""),
            entry(9_000_003, "Nobody There", 0, 24, "d41d8cd98f00b204e9800998ecf8427e"),
            entry(9_000_006, "Sexy Red", 2, 3, "4de2f4fb3acfe1812a1082ba1349df51"),
            // A picture of their own but fewer than five following: left out too.
            entry(9_000_009, "Four Fans With A Face", 1, super::FANS_WITH_PICTURE - 1, "852393d8817327803a7c8154ebfe5541"),
            entry(9_000_010, "Twenty Four Without", 1, super::FANS_FOR_NO_PICTURE - 1, ""),
            // Small, but an artist: a picture of their own, and five following...
            entry(9_000_005, "Small With A Face", 0, super::FANS_WITH_PICTURE, "852393d8817327803a7c8154ebfe5540"),
            // ...or no picture but a following (shown by their initial, not the grey stand-in).
            entry(9_000_004, "Followed Without A Face", 0, 500, "4de2f4fb3acfe1812a1082ba1349df51"),
            entry(9_000_007, "Just Followed Enough", 1, super::FANS_FOR_NO_PICTURE, ""),
        ]});
        let cards = super::found_artists(&found);
        assert_eq!(cards.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Sexyy Red", "Small With A Face", "Followed Without A Face", "Just Followed Enough"]);
        assert_eq!(cards[0].art.as_deref(), Some("https://cdn-images.dzcdn.net/images/artist/5b4a7d84536a2f0edde7eca15469057d/500x500-000000-80-0-0.jpg"));
        assert!(cards[1].art.is_some());
        assert_eq!((cards[2].art.as_deref(), cards[3].art.as_deref()), (None, None));
        // How many follow each is kept for the search to weigh them by.
        assert_eq!((super::fans("deezer:9000001"), super::fans("deezer:9000004"), super::fans("deezer:9999999")), (Some(80_865), Some(500), None));
        // The one rule: 4 with a picture out, 5 in; 24 without out, 25 in; unsaid in.
        assert!(super::too_few_fans(Some(4), true) && !super::too_few_fans(Some(5), true));
        assert!(super::too_few_fans(Some(24), false) && !super::too_few_fans(Some(25), false));
        assert!(!super::too_few_fans(None, false) && !super::too_few_fans(None, true));
        // An entry that doesn't say how many follow it isn't taken for empty.
        let unsaid = serde_json::json!({"data": [{"id": 9_000_008u64, "name": "Unsaid", "picture_big": "https://cdn-images.dzcdn.net/images/artist//500x500-000000-80-0-0.jpg"}]});
        assert_eq!(super::found_artists(&unsaid).len(), 1);
    }

    #[test]
    fn how_many_releases_an_artist_has_is_kept_and_unsaid_is_not_none() {
        let found = serde_json::json!({"data": [
            entry(9_100_001, "Has Albums", 12, 50_000, "5b4a7d84536a2f0edde7eca15469057e"),
            entry(9_100_002, "Only A Single", 1, 300, "5b4a7d84536a2f0edde7eca15469057f"),
            entry(9_100_003, "Nothing Out", 0, 300, "5b4a7d84536a2f0edde7eca154690570"),
            {"id": 9_100_004u64, "name": "Count Unsaid", "nb_fan": 300, "picture_big": "https://cdn-images.dzcdn.net/images/artist/5b4a7d84536a2f0edde7eca154690571/500x500-000000-80-0-0.jpg"},
        ]});
        assert_eq!(super::found_artists(&found).len(), 4);
        let releases = ["deezer:9100001", "deezer:9100002", "deezer:9100003", "deezer:9100004"].map(super::releases);
        assert_eq!(releases, [Some(12), Some(1), Some(0), None]);
        assert_eq!(releases.map(super::lists_no_releases), [false, false, true, false]);
    }


    /// A song of the catalogue's on release `album`, `n`th of it.
    fn on(album: &str, n: u32, name: &str) -> Track {
        Track { uri: format!("deezer:{album}{n:02}"), name: name.into(), artists: "Paint The Town Red".into(), album_id: format!("deezer:{album}"), duration_ms: 200_000 + n * 7_000, ..Default::default() }
    }
    fn release(id: &str, date: &str) -> Card {
        Card { id: format!("deezer:{id}"), name: id.into(), date: date.into(), ..Default::default() }
    }
    /// What `top_or_newest` came to, and what it asked for on the way.
    struct Chose {
        songs: Vec<Track>,
        newest: bool,
        /// The releases asked for, in turn.
        asked: Vec<String>,
        /// How many times the best known songs were asked for again.
        again: usize,
        /// How many times the releases were listed (a request of the card's own).
        listed: usize,
    }
    /// `top_or_newest` with the best known songs answered `first` (None: no answer),
    /// then `again` when asked again, the releases `kinds`, each one's songs as `shelf`
    /// has them.
    fn chose(first: Option<Vec<Track>>, again: Option<Vec<Track>>, kinds: [Vec<Card>; 3], shelf: &[(&str, Vec<Track>)], alive: bool) -> Chose {
        let (mut asked, mut agains, mut listed) = (Vec::new(), 0, 0);
        let (songs, newest) = top_or_newest(
            first,
            &mut || {
                agains += 1;
                again.clone()
            },
            &mut || {
                listed += 1;
                kinds.clone()
            },
            &|| alive,
            &mut |id| {
                asked.push(id.trim_start_matches("deezer:").to_owned());
                shelf.iter().find(|(r, _)| format!("deezer:{r}") == id).map(|(_, t)| t.clone()).unwrap_or_default()
            },
        );
        Chose { songs, newest, asked, again: agains, listed }
    }
    /// `chose` with the best known songs answered at once (`top`): never asked again.
    fn chosen(top: Vec<Track>, kinds: [Vec<Card>; 3], shelf: &[(&str, Vec<Track>)], alive: bool) -> (Vec<Track>, bool, Vec<String>) {
        let c = chose(Some(top), None, kinds, shelf, alive);
        assert_eq!(c.again, 0);
        (c.songs, c.newest, c.asked)
    }
    fn names(songs: &[Track]) -> Vec<&str> {
        songs.iter().map(|t| t.name.as_str()).collect()
    }

    /// An artist with albums and no best known songs (Paint The Town Red, artist 1326410:
    /// two albums, an empty top) has the songs of their newest album, in its order, each
    /// once, ten at most, and they are said to be that, not their best known.
    #[test]
    fn no_best_known_songs_gives_the_newest_albums() {
        let mut grand: Vec<Track> = ["Intro", "Rez Life", "Weastcoastin", "Used & Abused", "Don't Hate the Player", "No Tomorrow", "The Remedy", "Raise It Up", "Call'em What'chu Want", "Re-Educate", "Ride or Die", "Get Wild"].iter().zip(1..).map(|(n, i)| on("92523622", i, n)).collect();
        // The same song twice on it (another id) is listed once.
        grand.insert(2, Track { uri: "deezer:9252362299".into(), ..grand[1].clone() });
        let older = vec![on("1095284", 1, "Home Is Where The Hate Is")];
        let kinds = [vec![release("1095284", "2005-02-15"), release("92523622", "2019-03-30")], vec![], vec![]];
        let (songs, newest, asked) = chosen(Vec::new(), kinds, &[("92523622", grand), ("1095284", older)], true);
        assert!(newest);
        assert_eq!(asked, ["92523622"]);
        assert_eq!(names(&songs), ["Intro", "Rez Life", "Weastcoastin", "Used & Abused", "Don't Hate the Player", "No Tomorrow", "The Remedy", "Raise It Up", "Call'em What'chu Want", "Re-Educate"]);
    }

    /// An artist with best known songs has those, as they are, and no release is asked for.
    #[test]
    fn best_known_songs_stay_as_they_are() {
        let top: Vec<Track> = (1..=10).map(|i| on("777", i, &format!("Hit {i}"))).collect();
        let kinds = [vec![release("92523622", "2019-03-30")], vec![release("5", "2024-01-01")], vec![]];
        let (songs, newest, asked) = chosen(top.clone(), kinds, &[("92523622", vec![on("92523622", 1, "Intro")])], true);
        assert!(!newest && asked.is_empty());
        assert_eq!(songs.iter().map(|t| &t.uri).collect::<Vec<_>>(), top.iter().map(|t| &t.uri).collect::<Vec<_>>());
    }

    /// A newest release with nothing to play (no songs, or none with an id or a title)
    /// gives way to the next: albums newest first, then singles and EPs, then
    /// compilations; three releases asked for at most.
    #[test]
    fn an_unplayable_release_gives_way_to_the_next_three_at_most() {
        let broken = vec![Track { uri: String::new(), name: "No id".into(), ..Default::default() }, Track { name: "  ".into(), ..on("2", 1, "") }];
        let kinds = [vec![release("1", "2020-01-01"), release("2", "2019-01-01")], vec![release("3", "2024-05-05")], vec![release("4", "2025-01-01")]];
        let (songs, newest, asked) = chosen(Vec::new(), kinds.clone(), &[("2", broken.clone()), ("3", vec![on("3", 1, "Single")]), ("4", vec![on("4", 1, "Hits")])], true);
        assert_eq!(asked, ["1", "2", "3"]);
        assert!(newest && names(&songs) == ["Single"]);
        // With the third as empty as the first two, the fourth is never asked for.
        let (songs, newest, asked) = chosen(Vec::new(), kinds, &[("2", broken), ("4", vec![on("4", 1, "Hits")])], true);
        assert_eq!(asked, ["1", "2", "3"]);
        assert!(!newest && songs.is_empty());
    }

    /// Nothing at all (no best known, no releases), or the page left before a release
    /// is asked for: no songs, nothing asked.
    #[test]
    fn nothing_at_all_or_left_asks_nothing() {
        assert_eq!(chosen(Vec::new(), Default::default(), &[], true).2.len(), 0);
        let (songs, newest, asked) = chosen(Vec::new(), [vec![release("1", "2020-01-01")], vec![], vec![]], &[("1", vec![on("1", 1, "Intro")])], false);
        assert!(songs.is_empty() && !newest && asked.is_empty());
    }

    /// A release without a date comes after those with one; releases of one date are
    /// tried as the catalogue filed them.
    #[test]
    fn dates_missing_or_equal() {
        let kinds = [vec![release("undated", ""), release("a", "2019-03-30"), release("b", "2019-03-30")], vec![], vec![]];
        let (_, _, asked) = chosen(Vec::new(), kinds, &[], true);
        assert_eq!(asked, ["a", "b", "undated"]);
        let kinds = [vec![release("undated", ""), release("old", "1999-01-01")], vec![], vec![]];
        let (songs, _, asked) = chosen(Vec::new(), kinds, &[("undated", vec![on("9", 1, "Undated")]), ("old", vec![on("8", 1, "Old")])], true);
        assert_eq!((asked, names(&songs)), (vec!["old".to_owned()], vec!["Old"]));
    }

    /// Only an answer that lists songs (its data a list) is an answer: none at all,
    /// an error ("too many questions" among them) is no answer, not an empty list. A
    /// list of songs none of which can be read is an answer with none in it, as `top`
    /// always took it.
    #[test]
    fn a_failed_top_is_no_answer_an_empty_one_is_an_answer() {
        use serde_json::json;
        assert!(top_of(&Value::Null).is_none());
        assert!(top_of(&json!({"error": {"type": "Exception", "message": "Quota limit exceeded", "code": 4}})).is_none());
        assert!(top_of(&json!({"error": {"code": 800, "message": "no data"}})).is_none());
        assert!(top_of(&json!({"data": "?"})).is_none());
        assert_eq!(top_of(&json!({"data": [], "total": 0})).map(|t| t.len()), Some(0));
        assert_eq!(top_of(&json!({"data": [{"id": 0, "title": "x"}, {"title": "no id"}]})).map(|t| t.len()), Some(0));
        let song = json!({"data": [{"id": 659935032u64, "title": "Rez Life", "artist": {"id": 1326410, "name": "Paint The Town Red"}, "album": {"id": 92523622, "title": "The Grand Entry"}, "duration": 255}]});
        assert_eq!(top_of(&song).map(|t| names(&t).iter().map(|n| n.to_string()).collect::<Vec<_>>()), Some(vec!["Rez Life".to_owned()]));
    }

    /// The catalogue not answering for the best known songs is not their having none:
    /// asked again once (the page; the card asks once, its `again` none), and without
    /// an answer then, no songs, no release listed or asked for, nothing said to be the
    /// newest release's: as before there was any newest release.
    #[test]
    fn no_answer_asks_for_no_release() {
        let kinds = || [vec![release("92523622", "2019-03-30")], vec![], vec![]];
        let shelf = [("92523622", vec![on("92523622", 1, "Intro")])];
        let c = chose(None, None, kinds(), &shelf, true);
        assert!(c.songs.is_empty() && !c.newest && c.asked.is_empty());
        assert_eq!((c.again, c.listed), (1, 0));
        // An answer that there are none, on the second try: the newest release.
        let c = chose(None, Some(Vec::new()), kinds(), &shelf, true);
        assert!(c.newest && names(&c.songs) == ["Intro"]);
        assert_eq!((c.again, c.listed, c.asked.len()), (1, 1, 1));
        // An answer that there are none, at once: the newest release, not asked again.
        let c = chose(Some(Vec::new()), Some(vec![on("777", 1, "Hit")]), kinds(), &shelf, true);
        assert!(c.newest && names(&c.songs) == ["Intro"] && c.again == 0);
    }

    /// A first try that failed and a second that answered: their best known songs, as
    /// before, and no release asked for.
    #[test]
    fn a_failed_first_try_and_a_good_second_shows_the_best_known() {
        let top: Vec<Track> = (1..=3).map(|i| on("777", i, &format!("Hit {i}"))).collect();
        let c = chose(None, Some(top), [vec![release("92523622", "2019-03-30")], vec![], vec![]], &[("92523622", vec![on("92523622", 1, "Intro")])], true);
        assert_eq!(names(&c.songs), ["Hit 1", "Hit 2", "Hit 3"]);
        assert!(!c.newest && c.asked.is_empty());
        assert_eq!((c.again, c.listed), (1, 0));
    }
}
