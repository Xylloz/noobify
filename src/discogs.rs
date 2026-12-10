//! Digging by Discogs' catalogue of records: releases drawn by lot from its database
//! search (api.discogs.com), kept to a genre, a style, a country and some years, and
//! each turned into a couple of songs. It needs no account: Discogs answers anyone 25
//! times a minute, and 60 times with the listener's own personal access token, which
//! is free and can be typed into Settings.
//! Nothing is played from there: a song found here is `discogs:<release>-<n>` (the
//! n-th track of that release). Its audio is the video the release itself names for
//! it, when it names one that fits; otherwise it is matched on YouTube by artist,
//! title and length like a song from the other catalogue.

use crate::api::Track;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A song known only from Discogs.
pub fn is_found(uri: &str) -> bool {
    uri.starts_with("discogs:")
}

/// What a dig through Discogs is kept to. Nothing chosen in a row means all of it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wanted {
    /// One of `GENRES`, and one of that genre's styles; empty for any.
    pub genre: String,
    pub style: String,
    /// Where the record was released, as Discogs names countries ("US", "Japan").
    pub country: String,
    /// The times wanted: bit `e` for `dig::ERAS[e]`.
    pub eras: u8,
    /// How few owners a record may have: an index into `RARITIES`.
    pub rarity: u8,
}

/// Discogs' own genres (all but "Non-Music"), each with the styles most often filed
/// under it. The styles are a hand-picked short list: Discogs has several hundred.
pub const GENRES: [(&str, &[&str]); 14] = [
    ("Blues", &["Chicago Blues", "Country Blues", "Delta Blues", "Electric Blues", "Harmonica Blues", "Jump Blues", "Louisiana Blues", "Modern Electric Blues", "Piano Blues", "Rhythm & Blues", "Texas Blues"]),
    ("Brass & Military", &["Brass Band", "Marches", "Military", "Pipe & Drum"]),
    ("Children's", &["Educational", "Nursery Rhymes", "Story"]),
    ("Classical", &["Baroque", "Choral", "Classical", "Contemporary", "Impressionist", "Medieval", "Modern", "Neo-Classical", "Opera", "Renaissance", "Romantic"]),
    ("Electronic", &["Ambient", "Breakbeat", "Deep House", "Disco", "Downtempo", "Drum n Bass", "Dub", "Electro", "Experimental", "House", "IDM", "Italo-Disco", "Jungle", "Minimal", "New Wave", "Synth-pop", "Tech House", "Techno", "Trance", "Trip Hop", "UK Garage"]),
    ("Folk, World, & Country", &["African", "Bluegrass", "Celtic", "Country", "Fado", "Flamenco", "Folk", "Gospel", "Highlife", "Hindustani", "Laïkó", "Polka", "Raï"]),
    ("Funk / Soul", &["Afrobeat", "Boogie", "Contemporary R&B", "Disco", "Free Funk", "Funk", "Gospel", "Neo Soul", "New Jack Swing", "P.Funk", "Psychedelic", "Rhythm & Blues", "Soul", "Swingbeat"]),
    ("Hip Hop", &["Boom Bap", "Conscious", "Crunk", "Cut-up/DJ", "Electro", "G-Funk", "Gangsta", "Hardcore Hip-Hop", "Instrumental", "Jazzy Hip-Hop", "Pop Rap", "Thug Rap", "Trap", "Trip Hop", "Turntablism"]),
    ("Jazz", &["Afro-Cuban Jazz", "Avant-garde Jazz", "Big Band", "Bop", "Bossa Nova", "Contemporary Jazz", "Cool Jazz", "Dixieland", "Easy Listening", "Free Jazz", "Fusion", "Hard Bop", "Jazz-Funk", "Latin Jazz", "Modal", "Post Bop", "Smooth Jazz", "Soul-Jazz", "Spiritual Jazz", "Swing"]),
    ("Latin", &["Afro-Cuban", "Bolero", "Boogaloo", "Bossanova", "Cha-Cha", "Cumbia", "Guaracha", "Mambo", "MPB", "Merengue", "Ranchera", "Reggaeton", "Rumba", "Salsa", "Samba", "Son", "Tango"]),
    ("Pop", &["Ballad", "Bubblegum", "Chanson", "City Pop", "Europop", "Indie Pop", "J-pop", "K-pop", "Kayōkyoku", "Schlager", "Vocal"]),
    ("Reggae", &["Calypso", "Dancehall", "Dub", "Lovers Rock", "Ragga", "Reggae", "Reggae-Pop", "Rocksteady", "Roots Reggae", "Ska", "Soca"]),
    ("Rock", &["Alternative Rock", "Art Rock", "Blues Rock", "Classic Rock", "Folk Rock", "Garage Rock", "Hard Rock", "Heavy Metal", "Indie Rock", "Krautrock", "New Wave", "Pop Rock", "Post-Punk", "Prog Rock", "Psychedelic Rock", "Punk", "Rock & Roll", "Shoegaze", "Soft Rock", "Surf"]),
    ("Stage & Screen", &["Musical", "Score", "Soundtrack", "Theme"]),
];

/// Countries with a chip of their own, spelled as Discogs spells them; any other can
/// be typed.
pub const COUNTRIES: [&str; 18] = ["US", "UK", "Germany", "France", "Italy", "Japan", "Brazil", "Jamaica", "Nigeria", "Ghana", "Netherlands", "Spain", "Sweden", "Turkey", "India", "Colombia", "Mexico", "USSR"];

/// How rare a record may be asked to be, each with the number of Discogs members
/// owning it that it must stay under.
pub const RARITIES: [(&str, u64); 3] = [("Anything", u64::MAX), ("Under 500 owners", 500), ("Under 50 owners", 50)];

/// The styles to choose from within a genre; none while no genre is chosen.
pub fn styles(genre: &str) -> &'static [&'static str] {
    GENRES.iter().find(|g| g.0 == genre).map_or(&[], |g| g.1)
}

/// A release as the search lists it: enough to decide whether to look inside.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Hit {
    id: u64,
    /// "Artist - Title", as Discogs gives it.
    title: String,
    /// How many members own it.
    have: u64,
    /// Its cover, small and large. Discogs leaves these empty for some records.
    art: Option<String>,
    art_big: Option<String>,
}

/// One page of a search, and how many pages there are of it.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Found {
    pages: u64,
    hits: Vec<Hit>,
}

/// One song on a release. `secs` is 0 when Discogs does not say how long it is.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Song {
    title: String,
    artists: String,
    secs: u32,
    /// The YouTube video the release names for this song, when one fits it.
    video: Option<String>,
}

/// A YouTube video listed on a release: its id, what it is called (letters and
/// digits only, see `letters`) and how long it is.
struct Video {
    id: String,
    title: String,
    secs: u32,
}

/// What is kept of a release once it is looked inside.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Release {
    title: String,
    /// Where and when it came out, for the line under its title.
    country: String,
    year: u64,
    art: Option<String>,
    art_big: Option<String>,
    songs: Vec<Song>,
}

/// Some text of an answer, when it is there and not empty.
fn words(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// An artist's name as people write it: Discogs marks a name it spells differently
/// with "*" and tells namesakes apart with a number ("Starlight (12)").
pub(crate) fn plain(name: &str) -> String {
    let name = name.trim().trim_end_matches('*');
    match name.rsplit_once(" (") {
        Some((before, number)) if number.len() > 1 && number.ends_with(')') && number[..number.len() - 1].chars().all(|c| c.is_ascii_digit()) => before.trim_end_matches('*').to_owned(),
        _ => name.to_owned(),
    }
}

/// The artists of a release or of one track on it, as one line: each by the name
/// printed on this record (`anv`) when that differs from their usual one.
fn artists(v: &Value) -> String {
    let names = v.as_array().into_iter().flatten().filter_map(|a| words(&a["anv"]).or_else(|| words(&a["name"]))).map(|n| plain(&n));
    names.collect::<Vec<_>>().join(", ")
}

/// A length as Discogs writes it ("4:45", "1:02:03") in seconds; 0 when it is not given.
fn seconds(text: &str) -> u32 {
    let parts: Option<Vec<u32>> = text.trim().split(':').map(|p| p.parse().ok()).collect();
    match parts {
        Some(parts) if parts.len() <= 3 => parts.iter().fold(0u32, |all, p| all.saturating_mul(60).saturating_add(*p)),
        _ => 0,
    }
}

/// A name down to its letters and digits, for comparing. Unlike `lyrics::norm` what
/// is in brackets stays: "(Instrumental)" is what tells two tracks of a single apart.
fn letters(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The videos a release lists, those of them that are on YouTube.
fn videos(v: &Value) -> Vec<Video> {
    let listed = v["videos"].as_array().into_iter().flatten().filter_map(|x| {
        let id = x["uri"].as_str()?.split("v=").nth(1)?.get(..11)?;
        Some(Video { id: id.to_owned(), title: letters(x["title"].as_str().unwrap_or_default()), secs: x["duration"].as_u64().unwrap_or(0) as u32 })
    });
    listed.collect()
}

/// The video among a release's that is this song: its title has the song's in it,
/// and it is as long as the song to within five seconds when both lengths are known
/// (when one is not, anything over a quarter of an hour is taken for the whole
/// record and left). Of several, the one with the least else in its title, so the
/// plain song is not given its remix. A title of one or two letters fits anything
/// and is not gone by.
fn fitting(title: &str, secs: u32, videos: &[Video]) -> Option<String> {
    let want = letters(title);
    if want.chars().count() < 3 {
        return None;
    }
    let timed = |v: &Video| if secs > 0 && v.secs > 0 { v.secs.abs_diff(secs) <= 5 } else { v.secs.max(secs) <= 900 };
    videos.iter().filter(|v| v.title.contains(&want) && timed(v)).min_by_key(|v| v.title.chars().count()).map(|v| v.id.clone())
}

/// One page of search results, read from Discogs' answer.
fn found(v: &Value) -> Found {
    let hits = v["results"].as_array().into_iter().flatten().filter_map(|r| {
        Some(Hit { id: r["id"].as_u64()?, title: words(&r["title"])?, have: r["community"]["have"].as_u64().unwrap_or(0), art: words(&r["thumb"]), art_big: words(&r["cover_image"]) })
    });
    Found { pages: v["pagination"]["pages"].as_u64().unwrap_or(0), hits: hits.collect() }
}

/// A release, read from Discogs' answer: its songs are the entries of the tracklist
/// that are tracks (not the headings between them), each by its own artists when the
/// record names them (a compilation does) and by the record's otherwise.
fn release(v: &Value) -> Option<Release> {
    let by = artists(&v["artists"]);
    let listed = videos(v);
    let songs = v["tracklist"].as_array()?.iter().filter(|t| t["type_"].as_str().is_none_or(|kind| kind == "track")).filter_map(|t| {
        let (title, own, secs) = (words(&t["title"])?, artists(&t["artists"]), seconds(t["duration"].as_str().unwrap_or_default()));
        Some(Song { video: fitting(&title, secs, &listed), title, artists: if own.is_empty() { by.clone() } else { own }, secs })
    });
    Some(Release {
        title: words(&v["title"])?,
        country: v["country"].as_str().unwrap_or_default().to_owned(),
        year: v["year"].as_u64().unwrap_or(0),
        art: words(&v["thumb"]),
        art_big: words(&v["images"][0]["uri"]),
        songs: songs.collect(),
    })
}

/// The songs of a release as tracks to play. The search's cover is used when it has
/// one (it is the sharper), the release's own otherwise.
fn tracks(id: u64, r: &Release, hit: Option<&Hit>) -> Vec<Track> {
    let art = hit.and_then(|h| h.art.clone()).or(r.art.clone());
    let art_big = hit.and_then(|h| h.art_big.clone()).or(r.art_big.clone()).or(art.clone());
    let made = r.songs.iter().enumerate().filter(|(_, s)| !s.artists.is_empty()).map(|(n, s)| Track {
        uri: format!("discogs:{id}-{n}"),
        name: s.title.clone(),
        artists: s.artists.clone(),
        album: r.title.clone(),
        // The release it is on, which has a page (see `opened`, by any of its songs).
        album_id: format!("discogs:{id}-0"),
        art: art.clone().or(art_big.clone()),
        art_big: art_big.clone(),
        duration_ms: s.secs.saturating_mul(1000),
        ..Default::default()
    });
    made.collect()
}

/// A number after `x` that looks nothing like it, for drawing lots from one seed.
fn mixed(x: u64) -> u64 {
    let mut x = x.wrapping_add(0x9E3779B97F4A7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

/// The same things in an order decided by `lot`.
fn shuffled<T>(mut all: Vec<T>, lot: u64) -> Vec<T> {
    let mut lot = lot;
    for i in (1..all.len()).rev() {
        lot = mixed(lot);
        all.swap(i, (lot % (i as u64 + 1)) as usize);
    }
    all
}

/// At most `max` songs of a release, chosen by lot: single songs only (not a side-long
/// suite or a few seconds of talk; one of unknown length is taken on trust). With
/// `sure_first`, the songs in `sure` (those the release names a video for, which can
/// certainly be played) are drawn before the others.
fn picked(all: Vec<Track>, max: usize, lot: u64, sure: &[String], sure_first: bool) -> Vec<Track> {
    let songs: Vec<Track> = all.into_iter().filter(|t| t.duration_ms == 0 || (60_000..=900_000).contains(&t.duration_ms)).collect();
    let mut songs = shuffled(songs, lot);
    if sure_first {
        // (A stable sort: within each kind the lot's order stays.)
        songs.sort_by_key(|t| !sure.contains(&t.uri));
    }
    songs.into_iter().take(max).collect()
}

/// The releases of a page to look inside: at most `count`, by lot, each owned by
/// fewer than `under` members.
fn chosen(hits: Vec<Hit>, under: u64, count: usize, lot: u64) -> Vec<Hit> {
    shuffled(hits.into_iter().filter(|h| h.have < under).collect(), lot).into_iter().take(count).collect()
}

/// For a dig among rare records, where most releases have nothing on YouTube: of the
/// releases looked inside (each with whether it names a video for a song), those that
/// do, and of the others only as many as it takes to have `least` in all.
fn playable_first<T>(looked: Vec<(bool, T)>, least: usize) -> Vec<T> {
    let sure = looked.iter().filter(|(has, _)| *has).count();
    let mut spare = least.saturating_sub(sure);
    let mut kept = Vec::new();
    for (has, x) in looked {
        if has || spare > 0 {
            spare -= usize::from(!has);
            kept.push((has, x));
        }
    }
    kept.sort_by_key(|(has, _)| !has);
    kept.into_iter().map(|(_, x)| x).collect()
}

/// The uris of the songs a release names a fitting video for.
fn sure(id: u64, r: &Release) -> Vec<String> {
    r.songs.iter().enumerate().filter(|(_, s)| s.video.is_some()).map(|(n, _)| format!("discogs:{id}-{n}")).collect()
}

/// The years the chosen times cover, as of `this_year`; none when no time is chosen.
/// ("Before 1970" goes back to 1950: earlier than that little is on YouTube.)
fn years(eras: u8, this_year: u32) -> Vec<u32> {
    let spans = [(1950, 1969), (1970, 1979), (1980, 1989), (1990, 1999), (2000, 2009), (2010, this_year), (this_year - 1, this_year)];
    let mut all: Vec<u32> = spans.iter().enumerate().filter(|(e, _)| eras & (1 << e) != 0).flat_map(|(_, (from, to))| *from..=*to).collect();
    all.sort_unstable();
    all.dedup();
    all
}

pub(crate) use crate::http::encode;

/// The search for what is wanted, without its page. One year is asked for at a time,
/// drawn by lot from the times chosen: Discogs hands out only the first 10,000
/// results of a search, and a year at a time reaches the rest. With a rarity asked
/// for, the least-owned come first, so that the pages in reach are the rare ones.
fn query(w: &Wanted, year: Option<u32>) -> String {
    let mut q = "database/search?type=release&per_page=50".to_owned();
    for (name, value) in [("genre", &w.genre), ("style", &w.style), ("country", &w.country)] {
        if !value.trim().is_empty() {
            q += &format!("&{name}={}", encode(value.trim()));
        }
    }
    if let Some(year) = year {
        q += &format!("&year={year}");
    }
    if w.rarity > 0 {
        q += "&sort=have&sort_order=asc";
    }
    q
}

/// Which page of a search to ask for: any of those Discogs will hand out (the first
/// 10,000 results, 200 pages of 50), or the first while it is not known how many
/// there are.
fn page_at(pages: u64, lot: u64) -> u64 {
    1 + lot % pages.clamp(1, 200)
}

/// How long to wait (in ms) before asking again, so that no more than `most`
/// questions go out in any minute: `asked` is when the earlier ones went, oldest first.
fn pause(asked: &[u64], now: u64, most: usize) -> u64 {
    let recent: Vec<u64> = asked.iter().copied().filter(|at| at + 60_000 > now).collect();
    if recent.len() < most {
        return 0;
    }
    (recent[recent.len() - most] + 60_000).saturating_sub(now)
}

/// When each question to Discogs went in the last minute (ms since 1970), whoever
/// asked it: the dig, a release opened, or the songs' genres (see `genres`). All of
/// them share Discogs' one allowance.
static ASKED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
/// How many dig draws are under way: while one is, the background asks nothing.
static DIGGING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// When Discogs last asked for a pause (ms since 1970; 0: never this run).
static REFUSED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How long (ms) the background asks nothing after Discogs asked for a pause.
pub(crate) const REFUSED_REST: u64 = 10 * 60_000;

fn ms_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The questions a minute kept to: a little under the 60 Discogs allows with a token,
/// and the 25 without.
fn most(with_token: bool) -> usize {
    if with_token { 55 } else { 20 }
}

/// The most one dig draw asks: its search (twice, when a remembered page is gone)
/// and the releases it looks inside. The background leaves the minute this much room.
fn dig_room(with_token: bool) -> usize {
    looks(with_token, true).max(looks(with_token, false)) + 2
}

/// Waits for a turn to ask Discogs, which allows 60 questions a minute with a token
/// and 25 without; a little under that is kept to.
fn wait_turn(with_token: bool) {
    loop {
        let wait = {
            let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
            let now = ms_now();
            asked.retain(|at| at + 60_000 > now);
            let wait = pause(&asked, now, most(with_token));
            if wait == 0 {
                asked.push(now);
            }
            wait
        };
        if wait == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(wait.min(2_000)));
    }
}

/// Whether a question asked in the background (that nobody is waiting on) may go now:
/// never while a dig draw is under way, nor for a while after Discogs asked for a
/// pause, and only while the minute so far leaves a whole draw's room (`room`) under
/// the most (`most`), so a dig started next is never kept waiting by it.
fn spare(asked: &[u64], now: u64, most: usize, room: usize, digging: bool, refused_at: u64) -> bool {
    if digging || (refused_at > 0 && now < refused_at + REFUSED_REST) {
        return false;
    }
    asked.iter().filter(|at| *at + 60_000 > now).count() + room < most
}

/// Takes a turn for a question in the background when there is one to spare now (see
/// `spare`), without waiting: `false` when there isn't, and nothing is taken.
pub(crate) fn spare_turn(with_token: bool) -> bool {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let now = ms_now();
    asked.retain(|at| at + 60_000 > now);
    let digging = DIGGING.load(std::sync::atomic::Ordering::Relaxed) > 0;
    let ok = spare(&asked, now, most(with_token), dig_room(with_token), digging, REFUSED_AT.load(std::sync::atomic::Ordering::Relaxed));
    if ok {
        asked.push(now);
    }
    ok
}

/// A question asked with a turn already taken (see `spare_turn`).
pub(crate) fn ask_taken(path: &str, token: &str) -> Result<Value, String> {
    asked(path, token)
}

/// One answer from Discogs, or in a few words why there is none. The token goes in a
/// header and nowhere else: not into what is kept on disk, and not into an error.
fn ask(path: &str, token: &str) -> Result<Value, String> {
    wait_turn(!token.is_empty());
    asked(path, token)
}

/// `ask`, its turn already taken.
fn asked(path: &str, token: &str) -> Result<Value, String> {
    let mut asking = crate::http::get(&format!("https://api.discogs.com/{path}")).header("User-Agent", crate::http::USER_AGENT);
    if !token.is_empty() {
        asking = asking.header("Authorization", &format!("Discogs token={token}"));
    }
    match asking.call() {
        Ok(mut answer) => answer.body_mut().read_json().map_err(|_| "Discogs gave an answer that could not be read.".to_owned()),
        Err(ureq::Error::StatusCode(401 | 403)) => Err("Discogs did not take that token. Check it in Settings.".to_owned()),
        Err(ureq::Error::StatusCode(429)) => Err({
            REFUSED_AT.store(ms_now(), std::sync::atomic::Ordering::Relaxed);
            "Discogs asks for a pause: too many questions in a minute. Try again shortly.".to_owned()
        }),
        // (Never asked, offline: said as everything else says it, see `limits`.)
        Err(_) if !crate::net::up() => Err(format!("{}: Discogs is asked again once it is back online", crate::net::OFFLINE)),
        Err(_) => Err("Discogs is not answering.".to_owned()),
    }
}

/// One page of a search, kept for a day.
fn search(query: &str, page: u64, token: &str) -> Result<Found, String> {
    let mut trouble = None;
    let got = crate::youtube::kept(&format!("discogs {query}&page={page}"), 24, |f: &Found| f.hits.is_empty(), || match ask(&format!("{query}&page={page}"), token) {
        Ok(v) => found(&v),
        Err(e) => {
            trouble = Some(e);
            Found::default()
        }
    });
    trouble.map_or(Ok(got), Err)
}

/// A release looked inside, kept for a week: records do not change.
/// ("release2": since the video of each song is kept with it.)
fn looked_up(id: u64, token: &str) -> Option<Release> {
    crate::youtube::kept(&format!("discogs release2 {id}"), 168, |r: &Option<Release>| r.is_none(), || ask(&format!("releases/{id}"), token).ok().and_then(|v| release(&v)))
}

fn pages_file() -> std::path::PathBuf {
    crate::config::dir().join("discogs-pages.json")
}

/// How many pages each search asked so far has, so the next draw from it can be any
/// of them without asking for the first again.
fn pages_known() -> std::collections::HashMap<String, u64> {
    std::fs::read(pages_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn remember_pages(query: &str, pages: u64) {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut known = pages_known();
    if known.get(query) == Some(&pages) {
        return;
    }
    // Started over now and then, so years of digging do not pile up here.
    if known.len() >= 2_000 {
        known.clear();
    }
    known.insert(query.to_owned(), pages);
    let _ = crate::config::save(pages_file(), serde_json::to_string(&known).unwrap_or_default());
}

fn this_year() -> u32 {
    1970 + (crate::now_secs() / 31_556_952) as u32
}

/// The last thing that went wrong when asking Discogs, for the Dig page to say.
static TROUBLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Why the last draw brought nothing, when that was Discogs' doing.
pub fn trouble() -> Option<String> {
    TROUBLE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The line under the Dig page's title in this mode.
pub fn about() -> String {
    "Records drawn by lot from Discogs' catalogue, two songs from each. It keeps going as you listen.".to_owned()
}

/// How many releases one draw looks inside. Each is a question to Discogs, as the
/// search is, and a draw should fit in what a minute allows with room to spare: 55
/// with a token, 20 without. Among rare records more are looked at with a token,
/// since those that cannot be played are then left out.
fn looks(with_token: bool, rare: bool) -> usize {
    match (with_token, rare) {
        (true, true) => 25,
        (true, false) => 15,
        (false, _) => 12,
    }
}

/// The next stretch of a dig through Discogs: one page of the search for what is
/// wanted, a dozen or so of its releases by lot, and two songs by lot from each;
/// none of `have`. With a token in Settings it is asked as that account.
pub fn dig(have: &[String]) -> Vec<Track> {
    // (The background's questions wait while this draw is under way: see `spare`.)
    struct Digging;
    impl Drop for Digging {
        fn drop(&mut self) {
            DIGGING.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    DIGGING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _digging = Digging;
    let cfg = crate::config::load();
    let token = cfg.discogs_token.trim();
    let drawn = draw(&cfg.discogs, token, have);
    *TROUBLE.lock().unwrap_or_else(|e| e.into_inner()) = drawn.as_ref().err().cloned();
    drawn.unwrap_or_default()
}

fn draw(w: &Wanted, token: &str, have: &[String]) -> Result<Vec<Track>, String> {
    use crate::dig::chance;
    let all = years(w.eras, this_year());
    let asked = query(w, (!all.is_empty()).then(|| all[(chance() % all.len().max(1) as u64) as usize]));
    // One search a draw. Only when a remembered page is no longer there (the
    // catalogue moved on) is the first asked for instead.
    let page = page_at(pages_known().get(&asked).copied().unwrap_or(0), chance());
    let mut found = search(&asked, page, token);
    if page > 1 && !found.as_ref().is_ok_and(|f| !f.hits.is_empty()) {
        found = search(&asked, 1, token);
    }
    let found = found?;
    remember_pages(&asked, found.pages);
    let under = RARITIES[(w.rarity as usize).min(RARITIES.len() - 1)].1;
    let rare = w.rarity > 0;
    let hits = chosen(found.hits, under, looks(!token.is_empty(), rare), chance());
    // Each release with whether it names a video for one of its songs.
    let looked: Vec<(bool, Vec<Track>)> = crate::pool::scope(|s| {
        let inside = |hit: &Hit| {
            let r = looked_up(hit.id, token)?;
            let sure = sure(hit.id, &r);
            Some((!sure.is_empty(), picked(tracks(hit.id, &r, Some(hit)), 2, chance(), &sure, rare)))
        };
        let jobs: Vec<_> = hits.iter().map(|hit| s.spawn(move || inside(hit))).collect();
        jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
    });
    let songs: Vec<Vec<Track>> = if rare { playable_first(looked, 5) } else { looked.into_iter().map(|(_, songs)| songs).collect() };
    let songs: Vec<Vec<Track>> = songs.into_iter().take(15).collect();
    // The releases take turns, so two songs in a row are never from the same one.
    let mut out: Vec<Track> = Vec::new();
    for i in 0..2 {
        for t in songs.iter().filter_map(|of| of.get(i)) {
            if !have.contains(&t.uri) && !crate::dig::unwanted(t) && !out.iter().any(|o| o.uri == t.uri) {
                out.push(t.clone());
            }
        }
    }
    // As the listener's taste has them, those cooling off after a skip last.
    Ok(crate::dig::by_taste(out))
}

/// The release and the place on it that a song's uri names.
fn named(uri: &str) -> Option<(u64, usize)> {
    let (id, n) = uri.strip_prefix("discogs:")?.split_once('-')?;
    Some((id.parse().ok()?, n.parse().ok()?))
}

/// The release a song is on, as the link that opens it whichever of its songs it was
/// opened from: its first song's.
pub fn release_of(uri: &str) -> Option<String> {
    named(uri).map(|(id, _)| format!("discogs:{id}-0"))
}

/// The YouTube video a song's own release names for it, when it names one that fits.
/// `place` is the song's uri without "discogs:" ("<release>-<n>"), which is also how
/// its audio is filed.
pub fn video(place: &str) -> Option<String> {
    let (id, n) = named(&format!("discogs:{place}"))?;
    looked_up(id, crate::config::load().discogs_token.trim())?.songs.get(n)?.video.clone()
}

/// The song with this uri.
pub fn song(uri: &str) -> Option<Track> {
    let (_, _, _, all) = opened(uri)?;
    all.into_iter().find(|t| t.uri == uri)
}

/// The whole release a song is on, to open as a page: its title, where and when it
/// came out, its cover and its songs.
pub fn opened(uri: &str) -> Option<(String, String, Option<String>, Vec<Track>)> {
    let (id, _) = named(uri)?;
    let r = looked_up(id, crate::config::load().discogs_token.trim())?;
    let all = tracks(id, &r, None);
    let by = all.first().map(|t| t.artists.clone()).filter(|by| all.iter().all(|t| t.artists == *by)).unwrap_or_else(|| "Various".to_owned());
    let when = [by, r.country.clone(), if r.year > 0 { r.year.to_string() } else { String::new() }];
    let sub = when.iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
    Some((r.title.clone(), sub, r.art_big.clone().or(r.art.clone()), all))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release is saved to the library under one link, whichever of its songs its
    /// page was opened from: its first song's, which opens the release.
    #[test]
    fn a_release_is_known_by_one_link_from_any_of_its_songs() {
        assert_eq!(release_of("discogs:249504-3").as_deref(), Some("discogs:249504-0"));
        assert_eq!(release_of("discogs:249504-0").as_deref(), Some("discogs:249504-0"));
        assert!(release_of("deezer:12").is_none() && release_of("discogs:x-1").is_none());
        assert!(is_found(&release_of("discogs:249504-3").unwrap()));
    }

    /// Offline, a question to Discogs is said to have waited on the connection, in the
    /// words everything else uses: not "Discogs is not answering", which blames Discogs.
    #[test]
    fn offline_discogs_says_this_pc_is_offline() {
        std::thread::spawn(|| {
            crate::net::offline_here();
            let why = asked("database/search?q=offline-test", "").unwrap_err();
            assert!(why.starts_with(crate::net::OFFLINE), "{why}");
            assert!(!why.contains("not answering"), "{why}");
        })
        .join()
        .unwrap();
    }

    /// A search answer in the shape Discogs documents (and gave on 2026-11-20).
    const SEARCH: &str = r#"{"pagination":{"page":1,"pages":413,"per_page":50,"items":2063,"urls":{}},"results":[
        {"country":"Japan","year":"1975","format":["Vinyl","LP"],"label":["Baystate"],"type":"release","genre":["Jazz"],"style":["Hard Bop","Modal"],"id":1272912,"master_id":0,"uri":"/release/1272912","catno":"RVJ-6001","title":"Oscar Peterson Trio* - West Side Story","thumb":"https://i.discogs.com/small.jpeg","cover_image":"https://i.discogs.com/large.jpeg","resource_url":"https://api.discogs.com/releases/1272912","community":{"want":26,"have":52}},
        {"country":"South Africa","year":"1983","type":"release","genre":["Funk / Soul"],"style":["Boogie"],"id":12031925,"title":"Starlight (12) - Family Affair","thumb":"","cover_image":"","community":{"want":101,"have":3}},
        {"type":"release","title":"No id - Left out"}]}"#;

    /// A release in the same way: a heading among its tracks, one track by a guest.
    const RELEASE: &str = r#"{"id":249504,"year":1987,"country":"UK","title":"Never Gonna Give You Up","artists":[{"name":"Rick Astley (2)","anv":"","join":"","id":72872}],"thumb":"https://i.discogs.com/thumb.jpeg","images":[{"type":"primary","uri":"https://i.discogs.com/full.jpeg","uri150":"https://i.discogs.com/150.jpeg"}],"community":{"have":4188,"want":300},"videos":[
        {"uri":"https://www.youtube.com/watch?v=aaaaaaaaaaa","title":"Rick Astley - Never Gonna Give You Up (Instrumental) [HQ]","duration":210,"embed":true},
        {"uri":"https://www.youtube.com/watch?v=bbbbbbbbbbb","title":"Rick Astley - Never Gonna Give You Up (Official Video)","duration":214,"embed":true},
        {"uri":"https://www.youtube.com/watch?v=ccccccccccc","title":"Rick Astley - Never Gonna Give You Up (Extended)","duration":360,"embed":true},
        {"uri":"https://vimeo.com/1234","title":"Never Gonna Give You Up","duration":212}],"tracklist":[
        {"position":"","type_":"heading","title":"Side A","duration":""},
        {"position":"A","type_":"track","title":"Never Gonna Give You Up","duration":"3:32"},
        {"position":"B1","type_":"track","title":"Never Gonna Give You Up (Instrumental)","duration":""},
        {"position":"B2","type_":"track","title":"A Guest Spot","duration":"1:02:03","artists":[{"name":"Somebody Else*","anv":"S. Else","join":"&"},{"name":"Another (3)","anv":""}]}]}"#;

    #[test]
    fn a_search_answer_gives_its_releases_and_how_many_pages_there_are() {
        let f = found(&serde_json::from_str(SEARCH).unwrap());
        assert_eq!(f.pages, 413);
        assert_eq!(f.hits.iter().map(|h| (h.id, h.have)).collect::<Vec<_>>(), [(1272912, 52), (12031925, 3)]);
        assert_eq!(f.hits[0].title, "Oscar Peterson Trio* - West Side Story");
        assert_eq!(f.hits[0].art_big.as_deref(), Some("https://i.discogs.com/large.jpeg"));
        // An empty cover is no cover.
        assert!(f.hits[1].art.is_none() && f.hits[1].art_big.is_none());
        assert!(found(&Value::Null).hits.is_empty());
    }

    #[test]
    fn a_release_gives_its_tracks_and_not_its_headings() {
        let r = release(&serde_json::from_str(RELEASE).unwrap()).unwrap();
        assert_eq!((r.title.as_str(), r.country.as_str(), r.year), ("Never Gonna Give You Up", "UK", 1987));
        assert_eq!(r.songs.iter().map(|s| (s.title.as_str(), s.artists.as_str(), s.secs)).collect::<Vec<_>>(), [
            ("Never Gonna Give You Up", "Rick Astley", 212),
            ("Never Gonna Give You Up (Instrumental)", "Rick Astley", 0),
            ("A Guest Spot", "S. Else, Another", 3723),
        ]);
        assert!(release(&Value::Null).is_none());
    }

    #[test]
    fn songs_are_named_for_their_release_and_carry_its_cover() {
        let r = release(&serde_json::from_str(RELEASE).unwrap()).unwrap();
        let hit = Hit { id: 249504, art_big: Some("https://i.discogs.com/large.jpeg".into()), ..Default::default() };
        let all = tracks(249504, &r, Some(&hit));
        assert_eq!(all.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["discogs:249504-0", "discogs:249504-1", "discogs:249504-2"]);
        assert_eq!((all[0].album.as_str(), all[0].duration_ms), ("Never Gonna Give You Up", 212_000));
        // The search's large cover, and the release's own small one beside it.
        assert_eq!((all[0].art_big.as_deref(), all[0].art.as_deref()), (Some("https://i.discogs.com/large.jpeg"), Some("https://i.discogs.com/thumb.jpeg")));
        assert_eq!(tracks(249504, &r, None)[0].art_big.as_deref(), Some("https://i.discogs.com/full.jpeg"));
        assert_eq!(named(&all[2].uri), Some((249504, 2)));
        assert!(is_found(&all[0].uri) && named("deezer:5").is_none());
    }

    #[test]
    fn two_songs_at_most_are_picked_and_never_an_hour_long_one() {
        let r = release(&serde_json::from_str(RELEASE).unwrap()).unwrap();
        for lot in 0..20 {
            let two = picked(tracks(1, &r, None), 2, lot, &[], false);
            assert_eq!(two.len(), 2);
            assert!(two.iter().all(|t| t.name != "A Guest Spot") && two[0].uri != two[1].uri);
        }
        // Another lot, another order.
        let orders: std::collections::HashSet<String> = (0..20).map(|lot| picked(tracks(1, &r, None), 2, lot, &[], false)[0].uri.clone()).collect();
        assert_eq!(orders.len(), 2);
        // Among rare records the song with a video of its own is always the first drawn.
        assert!((0..20).all(|lot| picked(tracks(1, &r, None), 1, lot, &["discogs:1-1".to_owned()], true)[0].uri == "discogs:1-1"));
    }

    #[test]
    fn a_song_takes_the_video_its_release_names_for_it() {
        let r = release(&serde_json::from_str(RELEASE).unwrap()).unwrap();
        // The plain song: the video of its length, not the instrumental or the extended one.
        assert_eq!(r.songs[0].video.as_deref(), Some("bbbbbbbbbbb"));
        // No length given: the title decides, brackets and all.
        assert_eq!(r.songs[1].video.as_deref(), Some("aaaaaaaaaaa"));
        assert_eq!(r.songs[2].video, None);
        assert_eq!(sure(7, &r), ["discogs:7-0", "discogs:7-1"]);
        let listed = [Video { id: "x".into(), title: letters("Artist - A Whole Album"), secs: 2400 }, Video { id: "y".into(), title: letters("Artist - Intro"), secs: 0 }];
        // Too long for one song of unknown length; and a title of one letter fits nothing.
        assert_eq!(fitting("A Whole Album", 0, &listed), None);
        assert_eq!(fitting("A", 0, &listed), None);
        assert_eq!(fitting("Intro", 95, &listed).as_deref(), Some("y"));
    }

    #[test]
    fn a_rare_dig_keeps_the_releases_that_can_be_played() {
        let looked = |with: usize, without: usize| (0..without).map(|n| (false, 100 + n)).chain((0..with).map(|n| (true, n))).collect::<Vec<_>>();
        // Enough with videos: the others are left.
        assert_eq!(playable_first(looked(6, 9), 5), [0, 1, 2, 3, 4, 5]);
        // Too few: filled up from the others, which come after; all of them when there are none.
        assert_eq!(playable_first(looked(2, 9), 5), [0, 1, 100, 101, 102]);
        assert_eq!(playable_first(looked(0, 3), 5), [100, 101, 102]);
    }

    #[test]
    fn only_releases_rare_enough_are_looked_inside() {
        let hits = || found(&serde_json::from_str(SEARCH).unwrap()).hits;
        assert_eq!(chosen(hits(), u64::MAX, 15, 7).len(), 2);
        assert_eq!(chosen(hits(), 50, 15, 7).iter().map(|h| h.id).collect::<Vec<_>>(), [12031925]);
        assert_eq!(chosen(hits(), u64::MAX, 1, 7).len(), 1);
    }

    #[test]
    fn names_lose_the_marks_discogs_adds() {
        assert_eq!(plain("Starlight (12)"), "Starlight");
        assert_eq!(plain("Oscar Peterson Trio*"), "Oscar Peterson Trio");
        assert_eq!(plain("Various* (2)"), "Various");
        // A bracket that is part of the name stays.
        assert_eq!(plain("Sunny (Day)"), "Sunny (Day)");
        assert_eq!(plain("Chicago ()"), "Chicago ()");
    }

    #[test]
    fn lengths_are_read_in_seconds() {
        assert_eq!((seconds("4:45"), seconds("1:02:03"), seconds(""), seconds("about 3")), (285, 3723, 0, 0));
    }

    #[test]
    fn the_times_chosen_become_years() {
        assert!(years(0, 2026).is_empty());
        assert_eq!(years(1 << 1, 2026), (1970..=1979).collect::<Vec<_>>());
        assert_eq!((years(1, 2026)[0], years(1, 2026).len()), (1950, 20));
        // "2010s on" and "Right now" overlap; no year is there twice.
        assert_eq!(years(1 << 5 | 1 << 6, 2026), (2010..=2026).collect::<Vec<_>>());
        assert_eq!(years(1 << 6, 2026), [2025, 2026]);
    }

    #[test]
    fn the_search_asks_for_what_is_wanted_and_nothing_else() {
        assert_eq!(query(&Wanted::default(), None), "database/search?type=release&per_page=50");
        let w = Wanted { genre: "Funk / Soul".into(), style: "Rhythm & Blues".into(), country: " Japan ".into(), eras: 0, rarity: 1 };
        assert_eq!(query(&w, Some(1975)), "database/search?type=release&per_page=50&genre=Funk%20%2F%20Soul&style=Rhythm%20%26%20Blues&country=Japan&year=1975&sort=have&sort_order=asc");
    }

    #[test]
    fn a_page_is_drawn_from_those_discogs_hands_out() {
        // Not known yet: the first.
        assert_eq!(page_at(0, 99), 1);
        assert!((0..500).all(|lot| (1..=41).contains(&page_at(41, lot))));
        // 10,000 results at 50 a page is as far as it goes.
        assert_eq!((0..5000).map(|lot| page_at(2000, lot)).max(), Some(200));
    }

    #[test]
    fn questions_wait_once_a_minute_is_full() {
        assert_eq!(pause(&[1_000, 2_000], 3_000, 3), 0);
        // Three in the last minute: the next goes when the oldest of them is a minute old.
        assert_eq!(pause(&[1_000, 2_000, 2_500], 3_000, 3), 58_000);
        // Ones older than a minute do not count.
        assert_eq!(pause(&[1_000, 2_000, 2_500], 61_500, 3), 0);
        assert_eq!(pause(&[1_000, 2_000, 2_500, 50_000], 61_500, 3), 500);
    }

    #[test]
    fn the_background_asks_only_with_a_draws_room_to_spare() {
        let (most, room) = (most(false), dig_room(false));
        // A draw fits in the minute with room for the background's few.
        assert!(room < most && room >= looks(false, true) + 1);
        let minute: Vec<u64> = (0..(most - room - 1) as u64).map(|i| 100_000 + i).collect();
        assert!(spare(&minute, 120_000, most, room, false, 0), "one more fits");
        let full: Vec<u64> = (0..(most - room) as u64).map(|i| 100_000 + i).collect();
        assert!(!spare(&full, 120_000, most, room, false, 0), "the rest of the minute is the dig's");
        // A minute later those don't count.
        assert!(spare(&full, 161_000, most, room, false, 0));
        // Never while a draw is under way, whatever the minute holds.
        assert!(!spare(&[], 120_000, most, room, true, 0));
        // Nor for ten minutes after Discogs asked for a pause.
        assert!(!spare(&[], 120_000, most, room, false, 119_000));
        assert!(spare(&[], 119_000 + REFUSED_REST, most, room, false, 119_000));
        // With a token there is more to spare, and the same room kept.
        assert!(super::most(true) - dig_room(true) > most - room);
    }

    #[test]
    fn every_genre_has_styles_to_choose_from() {
        assert!(GENRES.iter().all(|g| !g.1.is_empty()));
        assert!(styles("Jazz").contains(&"Hard Bop") && styles("").is_empty());
    }
}
