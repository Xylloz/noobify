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
/// for it in the background (see `PLANNER`), so the song shows as playable. The record
/// itself only (`SoundRanked::studio`): the explicit one first, a clean edit when that
/// is all there is free. Asked at a gentle pace, one song after another.
pub(crate) fn sound_stand_in(t: &Track) -> Option<String> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    sound_ranked(t, &|query| paced(&LAST, Duration::from_secs(1), || crate::youtube::sound_candidates(query, SOUND_DEPTH))).studio.into_iter().next().map(|p| p.uri)
}

/// SoundCloud's uploads to play for a song the listener just started while YouTube
/// limits noobify, best first, at most three (the next is tried when one won't send):
/// the record itself if SoundCloud has it free (see `sound_stand_in`), else the closest
/// full-length take of it there is (a live one, a remix…), said to the listener as
/// such (the `bool`). Never waits behind the lookups made in the background: asked at
/// once, through SoundCloud's own gate as everything is.
pub(crate) fn sound_stand_ins_now(t: &Track) -> (Vec<String>, bool) {
    let ranked = sound_ranked(t, &|query| crate::youtube::sound_candidates(query, SOUND_DEPTH));
    let (picks, guess) = if ranked.studio.is_empty() { (ranked.guesses, true) } else { (ranked.studio, false) };
    let uris: Vec<String> = picks.into_iter().take(3).map(|p| p.uri).collect();
    (uris.clone(), guess && !uris.is_empty())
}

/// How many of SoundCloud's tracks a search for a stand-in asks for: enough that the
/// record is among them when the first dozen or so are Go+ previews of it, as a hit's
/// are, in the one request.
const SOUND_DEPTH: usize = 25;

/// SoundCloud's tracks for a song, ranked (see `rank_sound`): searched for by its lead
/// artist and title, cleaned up, and once more by the words it had before when that
/// finds nothing that is the record. Nothing while SoundCloud limits noobify.
pub(crate) fn sound_ranked(t: &Track, search: &dyn Fn(&str) -> Vec<crate::youtube::SoundCandidate>) -> SoundRanked {
    if crate::limits::SOUNDCLOUD.limited() {
        return SoundRanked::default();
    }
    let (first, again) = sound_query(t);
    if first.trim().is_empty() {
        return SoundRanked::default();
    }
    let mut pool = search(&first);
    let mut ranked = rank_sound(t, &pool);
    if ranked.studio.is_empty() && again != first && !again.trim().is_empty() && !crate::limits::SOUNDCLOUD.limited() {
        for c in search(&again) {
            if !pool.iter().any(|p| p.track.uri == c.track.uri) {
                pool.push(c);
            }
        }
        ranked = rank_sound(t, &pool);
    }
    // (yt-dlp's search, when SoundCloud's API couldn't be asked, says nothing of
    // previews: those are asked about, a few at a time, as everywhere.)
    let free = |picks: Vec<SoundPick>| -> Vec<SoundPick> {
        let tracks: Vec<Track> = picks.iter().take(6).map(|p| Track { uri: p.uri.clone(), ..Default::default() }).collect();
        let ok: Vec<String> = crate::youtube::sound_playable(tracks).into_iter().map(|t| t.uri).collect();
        picks.into_iter().filter(|p| ok.contains(&p.uri)).collect()
    };
    SoundRanked { studio: free(ranked.studio), guesses: free(ranked.guesses) }
}

/// The words a song is searched for on SoundCloud: its lead artist (the first credited
/// whose name is more than a sign, so not "¥$") and its title, without what SoundCloud's
/// uploads seldom say ("(feat. …)", "- 2011 Remaster", commas); and the words it was
/// searched for before ("artist title"), tried when those find nothing that fits.
pub fn sound_query(t: &Track) -> (String, String) {
    let want = want_of(t);
    let lead = want.shown.iter().find(|n| crate::search::name_key(n).chars().count() >= 2).cloned().unwrap_or_default();
    let title = want.core.replace(',', " ");
    let squeeze = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    (squeeze(format!("{lead} {title}")), squeeze(words(t).0.replace(',', " ")))
}

/// One of SoundCloud's tracks taken for a song: its uri, how well it fits, and whether
/// it is the clean (radio) edit.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundPick {
    pub uri: String,
    pub score: f32,
    pub clean: bool,
}

/// SoundCloud's tracks for a song, best first: `studio`, the record itself (each
/// explicit one before every clean edit); `guesses`, when SoundCloud has no free copy
/// of the record, its other full-length takes (live, remixed, covered…) of the same
/// song by name and artist, played only for a song the listener started, and said so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundRanked {
    pub studio: Vec<SoundPick>,
    pub guesses: Vec<SoundPick>,
}

/// What a song is, as its stand-ins are measured against it.
struct Want {
    /// Its artists, as credited ("¥$", "Kanye West", "Ty Dolla $ign").
    shown: Vec<String>,
    /// Their names as names are compared (see `search::name_key`), those that are more
    /// than a sign.
    keys: Vec<String>,
    /// Its title without brackets, featured artists or a " - 2011 Remaster" after it.
    core: String,
    core_key: String,
    /// Its title and artists in plain words, for what it says of itself ("Live", "Remix").
    said: String,
    ms: u32,
}

fn want_of(t: &Track) -> Want {
    let (artist, title, _) = crate::lyrics::wanted(t);
    // Everyone credited (a record's credits, or "A, B & C" as one line).
    let mut shown: Vec<String> = t.credits.iter().map(|c| c.0.clone()).filter(|c| !c.trim().is_empty()).collect();
    for line in [artist.as_str(), t.artists.as_str()] {
        if !shown.is_empty() {
            break;
        }
        for name in line.split([',', '&']).flat_map(|s| s.split(" feat. ")).flat_map(|s| s.split(" ft. ")).flat_map(|s| s.split(" x ")) {
            let name = name.trim();
            if !name.is_empty() && !shown.iter().any(|s| s == name) {
                shown.push(name.to_owned());
            }
        }
    }
    let keys: Vec<String> = shown.iter().map(|n| crate::search::name_key(n)).filter(|k| k.chars().count() >= 2).collect();
    let core = core_of(&title);
    Want { core_key: crate::search::name_key(&core), core, said: plain(&format!("{} {}", t.name, t.artists)), shown, keys, ms: t.duration_ms }
}

/// A title boiled down to the song's own name: no brackets, no "feat. …" after it, and
/// nothing after a dash ("Song - 2011 Remaster", "Song - Radio Edit").
fn core_of(title: &str) -> String {
    let mut s = crate::lyrics::unbracketed(title);
    for dash in [" - ", " – ", " — "] {
        if let Some((head, _)) = s.split_once(dash) {
            s = head.to_owned();
        }
    }
    let low = s.to_lowercase();
    if let Some(at) = [" feat. ", " feat ", " ft. ", " featuring ", " prod. ", " prod by "].iter().filter_map(|w| low.find(w)).min() {
        s.truncate(at);
    }
    s.trim().trim_matches('"').trim().to_owned()
}

/// Lower case, each run of anything but letters and digits one space, with a space at
/// either end: so " live " is found as a word, and "Sped-Up" reads as "sped up".
fn plain(s: &str) -> String {
    let mut out = String::from(" ");
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Whether `text` (see `plain`) says any of `words` that the song itself (`said`) doesn't.
fn says_other(text: &str, words: &[&str], said: &str) -> bool {
    words.iter().any(|w| {
        let w = format!(" {w} ");
        text.contains(&w) && !said.contains(&w)
    })
}

/// What makes an upload's title another take of the song, or not the song at all.
const TAKE_WORDS: &[&str] = &[
    "cover", "covers", "covered", "remix", "remixed", "remixes", "rmx", "rework", "refix", "flip", "bootleg", "mashup", "mash up", "vip", "karaoke", "instrumental", "acapella", "a cappella", "sped up", "speed up", "spedup", "speedup", "nightcore", "daycore", "slowed", "reverb", "8d", "bass boosted", "live", "concert", "unplugged", "acoustic", "session", "demo", "extended", "tribute", "piano", "guitar", "violin", "strings", "quartet", "orchestra", "orchestral", "lofi", "lo fi", "8 bit", "music box", "lullaby", "chopped", "screwed", "pitched", "phonk", "jersey club", "type beat", "reimagined", "rendition", "stripped", "backing track", "vocals only", "stems", "snippet", "leaked", "medley", "megamix", "1 hour", "loop", "edit", "dub", "club mix", "extended mix", "reprise", "parody",
];
/// What makes an uploader one who puts up other takes (a cover act, a slowed-down
/// channel), whatever its titles say.
const UPLOADER_WORDS: &[&str] = &[
    "cover", "covers", "karaoke", "piano", "pianos", "slowed", "reverb", "nightcore", "lofi", "lo fi", "tribute", "sped up", "spedup", "instrumental", "instrumentals", "remix", "remixes", "8 bit", "music box", "lullaby", "lullabies", "guitar", "violin", "quartet", "orchestra", "acoustic", "mashup", "mashups", "bootleg", "bootlegs",
];
/// What an upload's own tags say that makes it another take.
const TAG_WORDS: &[&str] = &["cover", "remix", "karaoke", "slowed", "sped up", "spedup", "nightcore", "bootleg", "mashup", "instrumental", "8d", "lofi", "lo fi", "reverb"];
/// What an upload's title may say beside the song's name that says nothing of it.
const NOISE_WORDS: &[&str] = &["official", "audio", "video", "music", "lyrics", "lyric", "visualizer", "visualiser", "hq", "hd", "4k", "explicit", "original", "mix", "version", "full", "song", "new", "out", "now", "free", "download"];
/// What makes it the clean (radio) edit of the record.
const CLEAN_WORDS: &[&str] = &["clean", "radio edit", "edited", "censored", "clean version", "radio version"];

/// Whether a track can't be heard whole: a Go+ preview however it is told, or a cut of
/// a song much longer.
fn preview_like(c: &crate::youtube::SoundCandidate, want_ms: u32) -> bool {
    let ms = c.track.duration_ms;
    c.preview || want_ms >= 45_000 && (28_500..=31_500).contains(&ms) || want_ms >= 60_000 && ms < 45_000
}

/// SoundCloud's tracks `pool` measured against the song `want` (see `SoundRanked`).
///
/// The record itself (`studio`): by one of its artists (the uploader, or the title's
/// "Artist - "), its title the song's own once boiled down, no word of another take in
/// the title, the uploader's name or the tags (unless the song itself says it), and
/// its length within 8 s (12 s for an artist's, label's or a release's own upload).
/// Ranked by who put it up (verified and the artist's own first, then the artist's or
/// a label's, then a fan's copy, with no more for a bare title), then how close its
/// length and title are, then how often it was played; a clean edit always after every
/// explicit one. A Go+ preview is never any of them.
pub fn rank_sound(want: &Track, pool: &[crate::youtube::SoundCandidate]) -> SoundRanked {
    use crate::search::name_key;
    let w = want_of(want);
    if w.core_key.is_empty() || w.keys.is_empty() {
        return SoundRanked::default();
    }
    struct Seen {
        pick: SoundPick,
        explicit: Option<bool>,
        studio: bool,
    }
    let mut seen: Vec<Seen> = Vec::new();
    for c in pool {
        if preview_like(c, w.ms) || seen.iter().any(|s| s.pick.uri == c.track.uri) {
            continue;
        }
        let ms = c.track.duration_ms;
        let (by, perma, publisher, full) = (name_key(&c.track.artists), name_key(&c.permalink), name_key(&c.pub_artist), name_key(&c.track.name));
        let names_artist = |k: &str| !k.is_empty() && w.keys.iter().any(|a| k.contains(a.as_str()) || k.chars().count() >= 4 && a.contains(k));
        let own = w.keys.iter().any(|a| [&by, &perma].iter().any(|k| **k == *a || ["official", "music", "vevo", "records"].iter().any(|s| **k == format!("{a}{s}"))));
        let by_publisher = names_artist(&publisher);
        let credited = names_artist(&by) || names_artist(&perma) || by_publisher || w.keys.iter().any(|a| full.contains(a.as_str()));
        let mentioned = credited || names_artist(&name_key(&c.tags)) || names_artist(&name_key(&c.about));
        // The title, with the artist's name before or after it taken off.
        let core = {
            let mut title = c.track.name.clone();
            for sep in [" - ", " – ", " — ", " | ", ": "] {
                if let Some((a, b)) = title.split_once(sep) {
                    let (ka, kb) = (name_key(a), name_key(b));
                    if names_artist(&ka) || ka == by {
                        title = b.to_owned();
                        break;
                    }
                    if names_artist(&kb) || kb == by {
                        title = a.to_owned();
                        break;
                    }
                }
            }
            core_of(&title)
        };
        let exact = name_key(&core) == w.core_key;
        // ("Song Official Audio", "Song HQ": the song, said less plainly.)
        let close = !exact && name_key(&plain(&core).split_whitespace().filter(|word| !NOISE_WORDS.contains(word)).collect::<Vec<_>>().join(" ")) == w.core_key;
        let named = full.contains(&w.core_key);
        let title_words = plain(&c.track.name);
        let clean = says_other(&title_words, CLEAN_WORDS, &w.said);
        // ("Radio Edit" is the clean edit, not another take: its "edit" isn't counted.)
        let unclean = if clean { CLEAN_WORDS.iter().fold(title_words.clone(), |t, cw| t.replace(&format!(" {cw} "), " ")) } else { title_words };
        let taken = says_other(&unclean, TAKE_WORDS, &w.said) || says_other(&plain(&c.track.artists), UPLOADER_WORDS, &w.said) || says_other(&plain(&c.tags), TAG_WORDS, &w.said);
        let vouched = c.verified || c.has_isrc || !c.label.is_empty();
        let off = ms.abs_diff(w.ms);
        let length_ok = if w.ms > 0 { ms > 0 && (off <= 8_000 || off <= 12_000 && vouched) } else { ms >= 60_000 && exact && (own || c.verified || c.plays >= 5_000) };
        let whole = ms >= if w.ms > 0 && w.ms < 60_000 { 45_000 } else { 60_000 } && (w.ms == 0 || ms <= w.ms.saturating_mul(2) + 60_000);
        let authority = if c.verified && (own || by_publisher || c.has_isrc) {
            0.45
        } else if own || c.has_isrc || !c.label.is_empty() && credited {
            0.30
        } else {
            0.0
        };
        let closeness = match (w.ms, off) {
            (0, _) => 0.10,
            (_, 0..=2_000) => 0.25,
            (_, 2_001..=4_000) => 0.20,
            (_, 4_001..=8_000) => 0.10,
            _ => 0.0,
        };
        let titled = if exact { 0.20 } else if close { 0.10 } else { 0.0 };
        let liked = 0.10 * ((c.plays.max(1) as f32).log10() / 8.0).min(1.0) + if c.followers >= 10_000 { 0.05 } else { 0.0 };
        let score = authority + closeness + titled + liked;
        let studio = credited && (exact || close) && !taken && length_ok && score >= 0.25;
        if studio || mentioned && named && whole {
            seen.push(Seen { pick: SoundPick { uri: c.track.uri.clone(), score: if clean && studio { score - 0.35 } else { score }, clean: clean && studio }, explicit: c.explicit, studio });
        }
    }
    // Said "not explicit" beside another copy said explicit: that one is the clean edit.
    if seen.iter().any(|s| s.studio && s.explicit == Some(true)) {
        for s in seen.iter_mut().filter(|s| s.studio && s.explicit == Some(false) && !s.pick.clean) {
            s.pick.clean = true;
            s.pick.score -= 0.35;
        }
    }
    let (mut studio, mut guesses): (Vec<SoundPick>, Vec<SoundPick>) = (Vec::new(), Vec::new());
    for s in seen {
        if s.studio { studio.push(s.pick) } else { guesses.push(s.pick) }
    }
    studio.sort_by(|a, b| a.clean.cmp(&b.clean).then(b.score.total_cmp(&a.score)));
    guesses.sort_by(|a, b| b.score.total_cmp(&a.score));
    SoundRanked { studio, guesses }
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

    /// A SoundCloud track found for a song, as its API describes it.
    fn sc(id: u32, by: &str, title: &str, secs: u32) -> crate::youtube::SoundCandidate {
        crate::youtube::SoundCandidate { track: song(&format!("soundcloud:{id}"), by, title, secs), plays: 1000, ..Default::default() }
    }

    /// Whether `candidate` is taken as the record itself.
    fn same_release(want: &Track, candidate: &Track) -> bool {
        rank_sound(want, &[crate::youtube::SoundCandidate { track: candidate.clone(), plays: 1000, ..Default::default() }]).studio.len() == 1
    }

    /// What stands in from SoundCloud has to be plainly the release: title and an artist,
    /// length within 8 s, and no other take of it.
    #[test]
    fn a_kept_stand_in_is_the_release_itself() {
        // A record (as an offline list's matched song is asked for).
        let record = song("", "The Smiths", "Heaven Knows I'm Miserable Now - 2011 Remaster", 214);
        assert!(same_release(&record, &song("soundcloud:1", "The Smiths", "Heaven Knows I'm Miserable Now", 215)));
        assert!(same_release(&record, &song("soundcloud:2", "Rough Trade", "The Smiths - Heaven Knows I'm Miserable Now (2011 Remaster)", 213)));
        assert!(same_release(&record, &song("soundcloud:3", "The Smiths", "Heaven Knows I'm Miserable Now [Official Audio]", 217)));
        // Up to 8 s off is the record (a release's silence at its end differs); more is not.
        assert!(same_release(&record, &song("soundcloud:4", "The Smiths", "Heaven Knows I'm Miserable Now", 221)));
        assert!(!same_release(&record, &song("soundcloud:4", "The Smiths", "Heaven Knows I'm Miserable Now", 224)));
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

    /// The uris `rank_sound` takes as the record, best first, and as its closest takes.
    fn ranked(want: &Track, pool: &[crate::youtube::SoundCandidate]) -> (Vec<String>, Vec<String>) {
        let r = rank_sound(want, pool);
        (r.studio.into_iter().map(|p| p.uri).collect(), r.guesses.into_iter().map(|p| p.uri).collect())
    }

    fn uri(id: u32) -> String {
        format!("soundcloud:{id}")
    }

    /// A cover, a remix, a slowed or karaoke take, by its title, its tags or the name of
    /// who put it up, is never the record (only, at most, a take of it by name).
    #[test]
    fn matcher_other_takes_are_never_the_record() {
        let want = song("", "Dua Lipa", "Levitating", 203);
        let mut tagged = sc(5, "Dua Lipa", "Levitating", 203);
        tagged.tags = "slowed reverb pop".into();
        let pool = [
            sc(1, "Some Singer", "Dua Lipa - Levitating (Acoustic Cover)", 203),
            sc(2, "DJ Nobody", "Levitating (Dua Lipa Remix)", 203),
            sc(3, "Dua Lipa", "Levitating (Sped Up)", 160),
            sc(4, "Karaoke Hits", "Dua Lipa - Levitating", 203),
            tagged,
            sc(6, "Piano Covers Daily", "Dua Lipa - Levitating", 203),
            sc(7, "Slowed Reverb Vault", "Dua Lipa - Levitating", 203),
            sc(8, "Dua Lipa", "Levitating (Instrumental)", 203),
        ];
        let (studio, _) = ranked(&want, &pool);
        assert!(studio.is_empty(), "{studio:?}");
        // With the record among them, it alone is the record.
        let mut with = pool.to_vec();
        with.push(sc(9, "Dua Lipa", "Levitating", 204));
        assert_eq!(ranked(&want, &with).0, vec![uri(9)]);
    }

    /// A hit's first dozen results on SoundCloud are Go+ previews of it: the free copy
    /// fifteenth is found, and no preview is ever taken, as the record or as a take.
    #[test]
    fn matcher_skips_go_plus_previews_for_the_free_copy_far_down() {
        let want = song("", "The Weeknd", "Blinding Lights", 200);
        let mut pool: Vec<_> = (1..=14)
            .map(|i| {
                let mut c = sc(i, "The Weeknd", "Blinding Lights", 200);
                (c.verified, c.preview, c.plays) = (true, true, 900_000_000);
                c
            })
            .collect();
        pool.push(sc(15, "The Weeknd", "Blinding Lights", 201));
        let (studio, guesses) = ranked(&want, &pool);
        assert_eq!(studio, vec![uri(15)]);
        assert!(guesses.is_empty());
        // A 30 s cut not said to be a preview is one all the same.
        assert!(ranked(&want, &[sc(16, "The Weeknd", "Blinding Lights", 30)]).0.is_empty());
    }

    /// Names with accents and signs in them are their plain spelling.
    #[test]
    fn matcher_reads_accented_and_symbol_artists() {
        assert_eq!(ranked(&song("", "Beyoncé", "Halo", 261), &[sc(1, "Beyonce", "Halo", 260)]).0, vec![uri(1)]);
        assert_eq!(ranked(&song("", "A$AP Rocky", "Praise The Lord (Da Shine)", 205), &[sc(2, "ASAP Rocky", "Praise The Lord (Da Shine)", 205)]).0, vec![uri(2)]);
        assert_eq!(ranked(&song("", "P!nk", "So What", 215), &[sc(3, "Pink", "So What", 215)]).0, vec![uri(3)]);
        assert_eq!(ranked(&song("", "Sigur Rós", "Hoppípolla", 268), &[sc(4, "sigur ros", "Hoppipolla", 268)]).0, vec![uri(4)]);
    }

    /// "Artist - Song" and "Song - Artist" are both the song, whoever put it up.
    #[test]
    fn matcher_takes_the_artist_on_either_side_of_the_dash() {
        let want = song("", "Radiohead", "Creep", 238);
        assert_eq!(ranked(&want, &[sc(1, "uploads4u", "Radiohead - Creep", 238)]).0, vec![uri(1)]);
        assert_eq!(ranked(&want, &[sc(2, "uploads4u", "Creep - Radiohead", 238)]).0, vec![uri(2)]);
        // A bare title by someone else names no artist: not the record, nor a take.
        assert_eq!(ranked(&want, &[sc(3, "uploads4u", "Creep", 238)]), (vec![], vec![]));
    }

    /// A song whose length isn't known takes only a whole track, under its own title,
    /// from the artist, a verified account or one much played.
    #[test]
    fn matcher_with_no_length_wants_an_authoritative_whole_track() {
        let want = song("", "Adele", "Hello", 0);
        assert_eq!(ranked(&want, &[sc(1, "Adele", "Hello", 295)]).0, vec![uri(1)]);
        assert!(ranked(&want, &[sc(2, "Adele", "Hello", 50)]).0.is_empty(), "too short to be the song");
        assert!(ranked(&want, &[sc(3, "fan page", "Adele - Hello", 295)]).0.is_empty(), "a fan's, little played");
        let mut played = sc(4, "fan page", "Adele - Hello", 295);
        played.plays = 2_000_000;
        assert_eq!(ranked(&want, &[played]).0, vec![uri(4)]);
    }

    /// The artist's own verified upload comes before a fan's copy of the same.
    #[test]
    fn matcher_puts_the_artists_verified_upload_before_a_fans() {
        let want = song("", "Lorde", "Royals", 190);
        let fan = sc(1, "lordefan99", "Lorde - Royals", 190);
        let mut own = sc(2, "Lorde", "Royals", 191);
        (own.verified, own.permalink) = (true, "lordemusic".into());
        assert_eq!(ranked(&want, &[fan, own]).0, vec![uri(2), uri(1)]);
    }

    /// 8 s off is the record; up to 12 s only for an upload vouched for (verified, a
    /// label's, or with the release's ISRC).
    #[test]
    fn matcher_gives_vouched_uploads_a_little_more_length() {
        let want = song("", "Coldplay", "Yellow", 266);
        assert!(ranked(&want, &[sc(1, "Coldplay", "Yellow", 276)]).0.is_empty());
        let mut isrc = sc(2, "Coldplay", "Yellow", 276);
        isrc.has_isrc = true;
        assert_eq!(ranked(&want, &[isrc.clone()]).0, vec![uri(2)]);
        isrc.track.duration_ms = 280_000;
        assert!(ranked(&want, &[isrc]).0.is_empty(), "14 s off");
    }

    /// The explicit record before its clean edit, however much more the clean one is
    /// played; the clean edit when the explicit one is Go+ only.
    #[test]
    fn matcher_prefers_explicit_and_falls_back_to_clean() {
        let want = song("", "Eminem", "Without Me", 290);
        let mut dirty = sc(1, "Eminem", "Without Me", 290);
        dirty.explicit = Some(true);
        let mut clean = sc(2, "Eminem", "Without Me", 290);
        (clean.explicit, clean.plays) = (Some(false), 50_000_000);
        let mut radio = sc(3, "Eminem", "Without Me (Radio Edit)", 289);
        radio.plays = 90_000_000;
        let r = rank_sound(&want, &[radio.clone(), clean.clone(), dirty.clone()]);
        assert_eq!(r.studio.len(), 3, "{:?}", r.studio);
        assert_eq!(r.studio[0].uri, uri(1));
        assert!(r.studio[1..].iter().all(|p| p.clean), "{:?}", r.studio);
        dirty.preview = true;
        let r = rank_sound(&want, &[dirty, radio]);
        assert_eq!(r.studio.len(), 1);
        assert_eq!((r.studio[0].uri.clone(), r.studio[0].clean), (uri(3), true));
    }

    /// With no free copy of the record, a full take of the song by its artist is the
    /// closest, kept apart as such (said to the listener), never a preview.
    #[test]
    fn matcher_offers_a_closest_take_only_when_no_record_is_free() {
        let want = song("", "Nirvana", "Smells Like Teen Spirit", 301);
        let mut preview = sc(1, "Nirvana", "Smells Like Teen Spirit", 301);
        preview.preview = true;
        let live = sc(2, "Nirvana", "Smells Like Teen Spirit (Live at Reading 1992)", 320);
        let cover = sc(3, "Covers Club", "Nirvana - Smells Like Teen Spirit (Cover)", 290);
        let (studio, guesses) = ranked(&want, &[preview, live, cover]);
        assert!(studio.is_empty());
        assert!(guesses.contains(&uri(2)) && !guesses.contains(&uri(1)), "{guesses:?}");
    }

    /// Only previews, or nothing that is the song: nothing at all.
    #[test]
    fn matcher_finds_nothing_in_previews_and_other_songs() {
        let want = song("", "Taylor Swift", "Anti-Hero", 200);
        let previews: Vec<_> = (1..=10)
            .map(|i| {
                let mut c = sc(i, "Taylor Swift", "Anti-Hero", 200);
                c.preview = true;
                c
            })
            .collect();
        assert_eq!(ranked(&want, &previews), (vec![], vec![]));
        let other = [sc(11, "Taylor Swift", "Shake It Off", 219), sc(12, "Someone Else", "Anti-Hero", 200)];
        assert_eq!(ranked(&want, &other), (vec![], vec![]));
    }

    /// Any credited artist names the record, and the search asks for the first whose
    /// name is more than a sign, with the title boiled down.
    #[test]
    fn matcher_reads_every_credited_artist_and_searches_by_the_lead() {
        let mut want = song("", "Calvin Harris, Dua Lipa", "One Kiss (with Dua Lipa)", 214);
        want.credits = vec![("Calvin Harris".into(), String::new()), ("Dua Lipa".into(), String::new())];
        assert_eq!(ranked(&want, &[sc(1, "Dua Lipa", "One Kiss", 214)]).0, vec![uri(1)]);
        let mut carnival = song("", "¥$, Kanye West, Ty Dolla $ign", "CARNIVAL (feat. Rich The Kid)", 264);
        carnival.credits = ["¥$", "Kanye West", "Ty Dolla $ign"].iter().map(|n| (n.to_string(), String::new())).collect();
        assert_eq!(sound_query(&carnival).0, "Kanye West CARNIVAL");
        assert_eq!(sound_query(&song("", "Ed Sheeran", "Shape of You - 2017 Remaster", 233)).0, "Ed Sheeran Shape of You");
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
