//! Stand-ins: while YouTube limits noobify, the same song from somewhere else, so a
//! song that would have to come from YouTube still plays. From Spotify (the whole
//! song, through the player's own Spotify, when an account that streams is signed
//! in), else an upload on SoundCloud, else a file on this PC; each matched strictly
//! by title, artist and length, and never a cover, remix or live take unless the song
//! itself is one. A song with no such match stays as it is: passed over until YouTube
//! answers again.
//!
//! They are looked for in the order they will be wanted: the songs to come in what is
//! playing (from the song playing on), then the listener's queue, then the page on
//! screen. Each list replaces the last of its kind, so a song no longer wanted (the
//! page was left) is not looked for after all. Two lookups at a time, each service
//! asked one at a time and at a gentle pace.

use crate::api::Track;
use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Where a song's stand-in comes from: a Spotify, SoundCloud or local song's uri.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StandIn {
    Spotify(String),
    SoundCloud(String),
    Local(String),
}

impl StandIn {
    /// The service, as said beside the song ("from Spotify").
    pub fn from(&self) -> &'static str {
        match self {
            StandIn::Spotify(_) => "Spotify",
            StandIn::SoundCloud(_) => "SoundCloud",
            StandIn::Local(_) => "this PC",
        }
    }

    pub fn uri(&self) -> &str {
        match self {
            StandIn::Spotify(u) | StandIn::SoundCloud(u) | StandIn::Local(u) => u,
        }
    }
}

/// Which list a song wanted comes from, the first looked at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// What is playing: the songs to come in its playlist, album or mix.
    Playing = 0,
    /// The listener's own queue, and the songs the player queued itself.
    Next = 1,
    /// The page on screen.
    Page = 2,
}

/// One way to look a song up: where it is asked, and the lookup.
pub(crate) type Service<'a> = (&'static str, &'a (dyn Fn(&Track) -> Option<StandIn> + Sync));

/// The songs wanted and what was found, by uri. One for the app (`PLANNER`); the
/// tests make their own.
pub(crate) struct Planner {
    plan: Mutex<Plan>,
    ready: Condvar,
}

#[derive(Default)]
struct Plan {
    tiers: [Vec<Track>; 3],
    /// What was found for each song looked up: `None` when nothing fits.
    found: BTreeMap<String, Option<StandIn>>,
    /// Being looked up now.
    looking: Vec<String>,
}

impl Planner {
    pub(crate) const fn new() -> Self {
        Self { plan: Mutex::new(Plan { tiers: [Vec::new(), Vec::new(), Vec::new()], found: BTreeMap::new(), looking: Vec::new() }), ready: Condvar::new() }
    }

    /// Wants these songs' stand-ins, in place of that list's last.
    pub(crate) fn want(&self, tier: Tier, tracks: Vec<Track>) {
        let mut plan = self.plan.lock().unwrap();
        let list = &mut plan.tiers[tier as usize];
        if list.len() == tracks.len() && list.iter().zip(&tracks).all(|(a, b)| a.uri == b.uri) {
            return;
        }
        *list = tracks;
        drop(plan);
        self.ready.notify_all();
    }

    /// Whether any list still wants this song.
    pub(crate) fn wanted(&self, uri: &str) -> bool {
        self.plan.lock().unwrap().tiers.iter().flatten().any(|t| t.uri == uri)
    }

    /// The next song to look up: the first not looked up yet, in the lists' order.
    fn next(&self) -> Option<Track> {
        let mut plan = self.plan.lock().unwrap();
        let plan = &mut *plan;
        let next = plan.tiers.iter().flatten().find(|t| !plan.found.contains_key(&t.uri) && !plan.looking.contains(&t.uri))?.clone();
        plan.looking.push(next.uri.clone());
        Some(next)
    }

    /// Looks up the next song wanted with `services`, in order, if there is one; false
    /// when there was none. Given up on between services once nothing wants it.
    pub(crate) fn step(&self, services: &[Service]) -> bool {
        let Some(t) = self.next() else { return false };
        let mut found = Some(None);
        for (name, look) in services {
            if !self.wanted(&t.uri) {
                crate::trace(&format!("stand-in: {} not wanted any more; not looked for on {name}", t.uri));
                found = None;
                break;
            }
            if let Some(stand) = look(&t) {
                crate::trace(&format!("stand-in: {} - {} from {name}: {}", t.artists, t.name, stand.uri()));
                found = Some(Some(stand));
                break;
            }
        }
        let mut plan = self.plan.lock().unwrap();
        plan.looking.retain(|u| *u != t.uri);
        if let Some(found) = found {
            plan.found.insert(t.uri, found);
        }
        true
    }

    /// The stand-in found for this song, if one was.
    pub(crate) fn found(&self, uri: &str) -> Option<StandIn> {
        self.plan.lock().unwrap().found.get(uri).cloned().flatten()
    }

    /// Forgets everything (YouTube answers again), but the song `keep`.
    fn forget(&self, keep: Option<&str>) {
        let mut plan = self.plan.lock().unwrap();
        plan.tiers = Default::default();
        plan.found.retain(|uri, _| Some(uri.as_str()) == keep);
    }

    /// Waits a while for something to look up.
    fn wait(&self) {
        let plan = self.plan.lock().unwrap();
        let _ = self.ready.wait_timeout(plan, Duration::from_secs(5));
    }
}

static PLANNER: Planner = Planner::new();

/// How many lookups at once.
const WORKERS: usize = 2;

/// The signed-in account's web API, for Spotify's search.
static SPOTIFY: Mutex<Option<crate::api::Api>> = Mutex::new(None);

/// The account the window is signed in with (none: Spotify isn't asked).
pub fn set_spotify(api: Option<crate::api::Api>) {
    *SPOTIFY.lock().unwrap() = api.filter(|a| a.connected());
}

/// Whether an account is kept for stand-ins (a test's view).
#[cfg(test)]
pub(crate) fn spotify_set() -> bool {
    SPOTIFY.lock().unwrap().is_some()
}

/// Whether this song would have to come from YouTube: not on this PC, not in the
/// song bank, and not its own service's to stream (offline, nothing streams).
pub fn needs_one(t: &Track) -> bool {
    let streams = crate::net::up() && (t.uri.starts_with("soundcloud:") || crate::player::spotify_streams(t) || crate::youtube::chose_sound(t));
    !t.unloaded() && !streams && !crate::local::is_local(&t.uri) && !crate::youtube::is_banked(t) && crate::youtube::source_for(t, true).is_some()
}

/// The demo's (`--demo`): stand-ins as if found, and nothing looked up.
static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// For the demo: every other of these songs that needs a stand-in has one, from
/// Spotify or SoundCloud by turns; the rest have none.
pub fn demo(tracks: &[Track]) {
    DEMO.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut plan = PLANNER.plan.lock().unwrap();
    for (i, t) in tracks.iter().filter(|t| needs_one(t)).enumerate() {
        let found = match i % 4 {
            0 => Some(StandIn::Spotify(format!("spotify:track:stand{i}"))),
            2 => Some(StandIn::SoundCloud(format!("soundcloud:stand{i}"))),
            _ => None,
        };
        plan.found.insert(t.uri.clone(), found);
    }
}

/// Whether stand-ins are wanted now: while YouTube limits noobify, and while this PC is
/// offline (see `net`), when only a file of its own can stand in.
fn looked_for() -> bool {
    crate::youtube::refused() || !crate::net::up()
}

/// Wants stand-ins for these songs (those that need one), while YouTube limits noobify
/// or this PC is offline.
pub fn want(tier: Tier, tracks: &[Track]) {
    if !looked_for() {
        return;
    }
    if DEMO.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    start();
    PLANNER.want(tier, tracks.iter().filter(|t| needs_one(t)).take(200).cloned().collect());
}

/// The stand-in that would play for this song now, if there is one: only while
/// YouTube limits noobify, and from Spotify only while it streams to this account.
/// Offline, only a file on this PC: Spotify's and SoundCloud's need the internet.
pub fn ready(t: &Track) -> Option<StandIn> {
    if !looked_for() {
        return None;
    }
    if !crate::net::up() {
        return PLANNER.found(&t.uri).filter(|s| matches!(s, StandIn::Local(_)));
    }
    PLANNER.found(&t.uri).filter(|s| !matches!(s, StandIn::Spotify(_)) || crate::player::spotify_streaming() || DEMO.load(std::sync::atomic::Ordering::Relaxed))
}

/// The song playing, and where its stand-in is from when it plays from one that
/// isn't banked under its name (Spotify's, a file here): for the tag beside it.
static PLAYING_FROM: Mutex<Option<(String, &'static str)>> = Mutex::new(None);

/// The player started this song from this stand-in (or from its own: `None`).
pub(crate) fn playing(uri: &str, from: Option<&StandIn>) {
    *PLAYING_FROM.lock().unwrap() = from.map(|s| (uri.to_owned(), s.from()));
}

/// Where what is heard of this song comes from, when that is a stand-in, for the
/// small tag beside it ("from Spotify"). The song playing says what it plays from;
/// another, what it would play from now.
pub fn heard_from(t: &Track) -> Option<&'static str> {
    if let Some((uri, from)) = PLAYING_FROM.lock().unwrap().as_ref()
        && *uri == t.uri
    {
        return Some(from);
    }
    if crate::youtube::banked_stand_in(t) {
        return Some("SoundCloud");
    }
    ready(t).map(|s| s.from())
}

/// YouTube answers again: nothing more is looked for, and what was found is let go of
/// (the song playing keeps its own, to its end).
pub(crate) fn lifted() {
    let keep = PLAYING_FROM.lock().unwrap().as_ref().map(|(uri, _)| uri.clone());
    PLANNER.forget(keep.as_deref());
}

/// This PC is back online: what was looked for while it wasn't (this PC's files alone)
/// is let go of, as the other services couldn't be asked; looked for again if wanted.
pub(crate) fn back_online() {
    lifted();
}

fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for _ in 0..WORKERS {
            crate::pool::spawn(|| {
                loop {
                    // (Offline, only this PC's files are looked through: what the others
                    // would have said is asked once back, see `back_online`.)
                    let online: &[Service] = &[("Spotify", &spotify), ("SoundCloud", &soundcloud), ("this PC", &local)];
                    let offline: &[Service] = &[("this PC", &local)];
                    if !looked_for() || !PLANNER.step(if crate::net::up() { online } else { offline }) {
                        PLANNER.wait();
                    }
                }
            });
        }
    });
}

/// Asks one service at a time, at least `gap` apart.
fn paced<R>(last: &Mutex<Option<Instant>>, gap: Duration, ask: impl FnOnce() -> R) -> R {
    let mut last = last.lock().unwrap();
    if let Some(wait) = last.map(|at| gap.saturating_sub(at.elapsed())) {
        std::thread::sleep(wait);
    }
    let out = ask();
    *last = Some(Instant::now());
    out
}

/// The search words for a song: "artist title".
fn words(t: &Track) -> (String, String, String) {
    let (artist, title, _) = crate::lyrics::wanted(t);
    (format!("{artist} {title}"), artist, title)
}

fn spotify(t: &Track) -> Option<StandIn> {
    let api = SPOTIFY.lock().unwrap().clone()?;
    // (Only what can be played: Spotify streams to Premium, and not to every app.)
    if !crate::player::spotify_streaming() || crate::limits::SPOTIFY.limited() {
        return None;
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let (query, ..) = words(t);
    let found = paced(&LAST, Duration::from_millis(300), || api.search_tracks(&query, 8)).ok()?;
    found.into_iter().find(|c| fits(t, c)).map(|c| StandIn::Spotify(c.uri))
}

fn soundcloud(t: &Track) -> Option<StandIn> {
    let found = sound_stand_in(t)?;
    // (Fetched under the song's own name in the bank, when it plays or is wanted soon.)
    crate::youtube::stands_in_for(t, &found);
    Some(StandIn::SoundCloud(found))
}

/// SoundCloud's upload that is this very song, by uri, if it has one: what stands in
/// when a song not looked up yet is fetched (see `youtube::stand_in`).
pub(crate) fn sound_stand_in(t: &Track) -> Option<String> {
    if crate::limits::SOUNDCLOUD.limited() {
        return None;
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let (query, ..) = words(t);
    let found = paced(&LAST, Duration::from_secs(1), || crate::youtube::sound_search(&query, 10));
    let fitting: Vec<Track> = found.into_iter().map(|(c, _)| c).filter(|c| same_release(t, c)).collect();
    crate::youtube::sound_playable(fitting).into_iter().next().map(|c| c.uri)
}

/// Whether SoundCloud's upload `candidate` is plainly the release `want` itself, as
/// strictly as a copy that is kept (an offline list's song, standing in until YouTube's
/// comes) asks: all of `fits`, and its length within 3 s, and its title the release's
/// own once both are boiled down (an "Artist - " before it, brackets, featured artists
/// and a " - 2011 Remaster" after it aside). When in doubt, no: the song waits for
/// YouTube's instead.
pub fn same_release(want: &Track, candidate: &Track) -> bool {
    if !fits(want, candidate) || (want.duration_ms / 1000).abs_diff(candidate.duration_ms / 1000) > 3 {
        return false;
    }
    let (artist, title, _) = crate::lyrics::wanted(want);
    let main = crate::lyrics::norm(artist.split([',', '&']).next().unwrap_or_default());
    // ("Song - 2011 Remaster", "Song - Radio Edit": the song.)
    let head = |s: &str| [" - ", " – ", " — "].iter().fold(s.to_owned(), |s, dash| s.split(dash).next().unwrap_or_default().to_owned());
    let own = crate::lyrics::norm(&head(&title));
    // An upload's title often names its artist first: "Artist - Song".
    let name = [" - ", " – ", " — "]
        .iter()
        .find_map(|dash| candidate.name.split_once(dash).filter(|(by, _)| !main.is_empty() && crate::lyrics::norm(by).contains(&main)).map(|(_, song)| song.to_owned()))
        .unwrap_or_else(|| candidate.name.clone());
    !own.is_empty() && crate::lyrics::norm(&head(&name)) == own
}

fn local(t: &Track) -> Option<StandIn> {
    crate::local::all().into_iter().filter(|c| !crate::local::missing(&c.uri)).find(|c| fits(t, c)).map(|c| StandIn::Local(c.uri))
}

/// What makes a song another take of it, unless the song itself says so.
const OTHER_TAKES: [&str; 28] = [
    "cover", "remix", "rework", "mashup", "bootleg", "flip", "vip", "karaoke", "instrumental", "acapella", "a cappella", "sped up", "speed up", "nightcore", "slowed", "reverb", "8d", "bass boosted", "live", "concert", "unplugged", "acoustic", "session", "demo", "extended", "tribute", "edit", "mix",
];

/// Whether a song titled `candidate` is another take of the one titled `want` (a cover,
/// a remix, a live one...), which `want` itself isn't.
pub fn another_take(want: &str, candidate: &str) -> bool {
    let said = |text: &str, word: &str| {
        let low = format!(" {} ", text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>());
        low.contains(&format!(" {word} "))
    };
    OTHER_TAKES.iter().any(|w| said(candidate, w) && !said(want, w))
}

/// Whether `candidate` is the very song `want` is:its title and artist, its length
/// within a few seconds (both known), and no other take of it.
pub fn fits(want: &Track, candidate: &Track) -> bool {
    let (artist, title, _) = crate::lyrics::wanted(want);
    let (secs, length) = (want.duration_ms / 1000, candidate.duration_ms / 1000);
    if secs == 0 || length == 0 || secs.abs_diff(length) > 6 {
        return false;
    }
    if another_take(&want.name, &candidate.name) {
        return false;
    }
    // (By any of its artists, as a list of them or as one uploader.)
    let by = if candidate.credits.is_empty() { candidate.artists.clone() } else { candidate.credits.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ") };
    // Its artist by name, in the artists or the title ("Artist - Song"): a song of the
    // same name by someone else is another song, however well the rest fits.
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let named = plain(artist.split([',', '&']).next().unwrap_or_default());
    if named.is_empty() || !(plain(&by).contains(&named) || plain(&candidate.name).contains(&named)) {
        return false;
    }
    crate::youtube::fit(&artist, &title, secs, &candidate.name, &by, length as f64).is_some_and(|fit| fit >= 0.6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn song(uri: &str, artist: &str, name: &str, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn a_stand_in_is_the_very_song_or_none() {
        let want = song("youtube:aaaaaaaaaaa", "Rick Astley", "Rick Astley - Never Gonna Give You Up (Official Video)", 213);
        assert!(fits(&want, &song("spotify:track:x", "Rick Astley", "Never Gonna Give You Up", 214)));
        assert!(fits(&want, &song("soundcloud:1", "Rick Astley", "Never Gonna Give You Up", 211)));
        // Another take, another length, another artist, another song: none.
        assert!(!fits(&want, &song("spotify:track:y", "Rick Astley", "Never Gonna Give You Up - Live", 214)));
        assert!(!fits(&want, &song("soundcloud:2", "DJ Someone", "Never Gonna Give You Up (Rick Astley Remix)", 213)));
        assert!(!fits(&want, &song("soundcloud:3", "Fan", "Never Gonna Give You Up (Cover)", 213)));
        assert!(!fits(&want, &song("spotify:track:z", "Rick Astley", "Never Gonna Give You Up", 230)));
        assert!(!fits(&want, &song("spotify:track:w", "Someone Else", "Never Gonna Give You Up", 213)));
        assert!(!fits(&want, &song("spotify:track:v", "Rick Astley", "Together Forever", 213)));
        // Nor one whose length isn't known.
        assert!(!fits(&want, &song("local:1", "Rick Astley", "Never Gonna Give You Up", 0)));
        // A live song's stand-in may be live: it is the song.
        let live = song("youtube:bbbbbbbbbbb", "Nirvana", "Nirvana - About A Girl (Live On MTV Unplugged)", 217);
        assert!(fits(&live, &song("spotify:track:u", "Nirvana", "About A Girl (Live On MTV Unplugged, 1993)", 217)));
    }

    /// What is kept on this PC from SoundCloud for now has to be plainly the release:
    /// title and main artist, length within 3 s, and no other take of it.
    #[test]
    fn a_kept_stand_in_is_the_release_itself() {
        // A record (as an offline list's matched song is asked for).
        let record = song("", "The Smiths", "Heaven Knows I'm Miserable Now - 2011 Remaster", 214);
        assert!(same_release(&record, &song("soundcloud:1", "The Smiths", "Heaven Knows I'm Miserable Now", 215)));
        assert!(same_release(&record, &song("soundcloud:2", "Rough Trade", "The Smiths - Heaven Knows I'm Miserable Now (2011 Remaster)", 213)));
        assert!(same_release(&record, &song("soundcloud:3", "The Smiths", "Heaven Knows I'm Miserable Now [Official Audio]", 217)));
        // Too long or short by more than 3 s, though `fits` would let 6 through.
        assert!(!same_release(&record, &song("soundcloud:4", "The Smiths", "Heaven Knows I'm Miserable Now", 219)));
        assert!(fits(&record, &song("soundcloud:4", "The Smiths", "Heaven Knows I'm Miserable Now", 219)));
        // Another title that only starts or ends the same, another take, another artist.
        assert!(!same_release(&record, &song("soundcloud:5", "The Smiths", "Heaven Knows I'm Miserable Now Pt. 2", 214)));
        assert!(!same_release(&record, &song("soundcloud:6", "The Smiths", "Heaven Knows I'm Miserable Now (Sped Up)", 214)));
        assert!(!same_release(&record, &song("soundcloud:7", "The Smiths", "Heaven Knows I'm Miserable Now - Live at Brixton", 214)));
        assert!(!same_release(&record, &song("soundcloud:8", "The Smiths", "Heaven Knows I'm Miserable Now (Club Edit)", 214)));
        assert!(!same_release(&record, &song("soundcloud:9", "Morrissey Fan", "Heaven Knows I'm Miserable Now", 214)));
        assert!(!same_release(&record, &song("soundcloud:10", "The Smiths", "Heaven Knows I'm Miserable Now", 0)));
        // A video's title ("Artist - Song (Official Video)"), as a YouTube song's is.
        let video = song("youtube:aaaaaaaaaaa", "Rick Astley", "Rick Astley - Never Gonna Give You Up (Official Video)", 213);
        assert!(same_release(&video, &song("soundcloud:11", "Rick Astley", "Never Gonna Give You Up", 211)));
        assert!(!same_release(&video, &song("soundcloud:12", "Rick Astley", "Never Gonna Give You Up (Extended Mix)", 213)));
        // An edit is fine for a release that is the edit.
        let edit = song("", "Daft Punk", "One More Time - Radio Edit", 320);
        assert!(same_release(&edit, &song("soundcloud:13", "Daft Punk", "One More Time (Radio Edit)", 320)));
    }

    #[test]
    fn songs_are_looked_up_in_the_order_they_are_wanted() {
        let p = Planner::new();
        let asked = Mutex::new(Vec::new());
        let look = |t: &Track| {
            asked.lock().unwrap().push(t.uri.clone());
            None
        };
        p.want(Tier::Page, vec![song("p1", "", "", 1), song("p2", "", "", 1)]);
        p.want(Tier::Next, vec![song("n1", "", "", 1)]);
        p.want(Tier::Playing, vec![song("now", "", "", 1), song("after", "", "", 1)]);
        while p.step(&[("fake", &look)]) {}
        assert_eq!(*asked.lock().unwrap(), ["now", "after", "n1", "p1", "p2"]);
        // Each is looked up once.
        p.want(Tier::Page, vec![song("p1", "", "", 1), song("p3", "", "", 1)]);
        while p.step(&[("fake", &look)]) {}
        assert_eq!(asked.lock().unwrap().last().map(String::as_str), Some("p3"));
        assert_eq!(asked.lock().unwrap().len(), 6);
    }

    #[test]
    fn a_song_no_longer_wanted_is_not_looked_for() {
        let p = Planner::new();
        p.want(Tier::Page, vec![song("a", "", "", 1), song("b", "", "", 1)]);
        // Leaving the page while "a" is looked up: its other services aren't asked,
        // nothing is noted against it, and "b" is never looked up.
        let calls = AtomicUsize::new(0);
        let first = |_: &Track| {
            calls.fetch_add(1, Ordering::SeqCst);
            p.want(Tier::Page, vec![song("c", "", "", 1)]);
            None
        };
        let second = |_: &Track| {
            calls.fetch_add(1, Ordering::SeqCst);
            Some(StandIn::SoundCloud("soundcloud:1".into()))
        };
        assert!(p.step(&[("one", &first), ("two", &second)]));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!p.wanted("a") && p.found("a").is_none());
        // The next is the new page's, found by the second service.
        let none = |_: &Track| None;
        assert!(p.step(&[("one", &none), ("two", &second)]));
        assert_eq!(p.found("c"), Some(StandIn::SoundCloud("soundcloud:1".into())));
        assert!(!p.step(&[("one", &none)]));
    }

    #[test]
    fn services_are_asked_in_order_and_the_first_match_stands_in() {
        let p = Planner::new();
        p.want(Tier::Playing, vec![song("x", "", "", 1)]);
        let order = Mutex::new(Vec::new());
        let spotify = |_: &Track| {
            order.lock().unwrap().push("Spotify");
            None
        };
        let sound = |_: &Track| {
            order.lock().unwrap().push("SoundCloud");
            Some(StandIn::SoundCloud("soundcloud:9".into()))
        };
        let here = |_: &Track| {
            order.lock().unwrap().push("this PC");
            Some(StandIn::Local("local:1".into()))
        };
        p.step(&[("Spotify", &spotify), ("SoundCloud", &sound), ("this PC", &here)]);
        assert_eq!(*order.lock().unwrap(), ["Spotify", "SoundCloud"]);
        assert_eq!(p.found("x").map(|s| s.from()), Some("SoundCloud"));
    }

    #[test]
    fn once_youtube_answers_only_the_song_playing_keeps_its_stand_in() {
        let p = Planner::new();
        p.want(Tier::Playing, vec![song("playing", "", "", 1), song("later", "", "", 1)]);
        let found = |t: &Track| Some(StandIn::Local(format!("local:{}", t.uri)));
        while p.step(&[("this PC", &found)]) {}
        p.forget(Some("playing"));
        assert!(p.found("playing").is_some() && p.found("later").is_none());
        assert!(!p.wanted("later"));
    }
}
