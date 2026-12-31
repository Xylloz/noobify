//! What is got ready while "Choose a version" is open, so the version picked is heard
//! sooner: a yt-dlp waiting for its page (see `spare`), and where the sound is of the
//! versions likeliest to be picked (see `address`): the first of the list, and any the
//! pointer rests on.
//!
//! The second is asked of YouTube, so it keeps to what `playfirst` allows: nothing in
//! Strict Play-Only, nothing while a song is getting ready to be heard or noobify is
//! busy with YouTube, each one of background work's twenty an hour, and `MOST` a window.
//! A version got ready and picked is not asked for again.

use super::*;

struct Picking {
    source: Source,
    key: String,
    /// The versions got ready, or being got ready.
    wanted: Vec<String>,
    /// The one picked, and when: only it is still wanted.
    picked: Option<(String, std::time::Instant)>,
}

static PICKING: Mutex<Option<Picking>> = Mutex::new(None);

/// The most versions got ready for one window.
const MOST: usize = 4;
/// How many of the list's first are, unasked.
pub const FIRST: usize = 2;
/// How long after a version was picked it may still be on its way to being played.
const PICKED_FOR: Duration = Duration::from_secs(15);

/// The window for one song's versions: what was got ready for it is let go of as this
/// is dropped, but for the version picked.
pub struct Picker(());

impl Drop for Picker {
    fn drop(&mut self) {
        let mut picking = PICKING.lock().unwrap();
        if picking.as_ref().is_some_and(|p| p.picked.is_none()) {
            *picking = None;
        }
    }
}

/// The window opened for `track`.
pub fn open(track: &Track) -> Option<Picker> {
    pickable(track)?;
    let source = source_for(track, true)?;
    let key = key_of(&source);
    *PICKING.lock().unwrap() = Some(Picking { source, key: key.clone(), wanted: Vec::new(), picked: None });
    if !refused() {
        spare::get_ready(key);
    }
    Some(Picker(()))
}

/// Whether the window is open for the song filed under `key`, or a version of it was
/// picked just now.
pub(super) fn on(key: &str) -> bool {
    PICKING.lock().unwrap().as_ref().is_some_and(|p| p.key == key && p.picked.as_ref().is_none_or(|(_, at)| at.elapsed() < PICKED_FOR))
}

fn wanted(key: &str, id: &str) -> bool {
    PICKING.lock().unwrap().as_ref().is_some_and(|p| p.key == key && p.picked.as_ref().is_none_or(|(picked, at)| picked == id && at.elapsed() < PICKED_FOR))
}

/// When versions were picked lately.
static PICKS: Mutex<Vec<std::time::Instant>> = Mutex::new(Vec::new());
/// More picked than this within `SWITCHING` is trying them out one after another: each
/// is asked for as it is played, and no more is asked for others beside it.
const SWITCHES: usize = 2;
const SWITCHING: Duration = Duration::from_secs(60);

/// Whether nothing is got ready now, however likely: YouTube is asked a lot already, by
/// songs changed quickly or by versions tried one after another.
fn sheds(pace: Pace, picks: usize) -> bool {
    pace >= Pace::Busy || picks > SWITCHES
}

fn picks_lately() -> usize {
    let mut picks = PICKS.lock().unwrap();
    picks.retain(|at| at.elapsed() < SWITCHING);
    picks.len()
}

/// The version `id` was picked: the others are let go of.
pub fn picked(id: &str) {
    PICKS.lock().unwrap().push(std::time::Instant::now());
    if let Some(p) = PICKING.lock().unwrap().as_mut() {
        p.picked = Some((id.to_owned(), std::time::Instant::now()));
    }
}

/// These versions (YouTube's ids) are likely to be picked.
pub fn likely(ids: Vec<String>) {
    if crate::playfirst::mode() == crate::playfirst::Mode::Strict || sheds(pace(), picks_lately()) {
        return;
    }
    for id in ids {
        let (source, key) = {
            let mut picking = PICKING.lock().unwrap();
            let Some(p) = picking.as_mut().filter(|p| p.picked.is_none()) else { return };
            if p.wanted.len() >= MOST || p.wanted.contains(&id) {
                continue;
            }
            p.wanted.push(id.clone());
            (p.source.clone(), p.key.clone())
        };
        crate::pool::spawn(move || get_ready(&source, &key, &id));
    }
}

fn get_ready(source: &Source, key: &str, id: &str) {
    if address::known_of(key, id) {
        return;
    }
    // (Not begun once one is picked: it is asked for as it is played.)
    let still = || PICKING.lock().unwrap().as_ref().is_some_and(|p| p.key == key && p.picked.is_none());
    while still() && !(crate::playfirst::calm() && crate::playfirst::a_turn()) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if !still() || sheds(pace(), picks_lately()) || address::known_of(key, id) || !crate::playfirst::take(crate::playfirst::Lane::Rest, key) {
        return;
    }
    crate::limits::in_lane(crate::limits::flight::Lane::Picker, || address::prepare_version(source, id, &|| wanted(key, id)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// The locks a test of picking takes, YouTube answering; and a song of its own, its
    /// source, its key in the bank and its files there gone.
    fn begun(id: &str) -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>, Track, Source, std::path::PathBuf) {
        let turn = crate::limits::tests::lock();
        let song = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        crate::store::test_profile();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        make_bank();
        let track = Track { uri: format!("spotify:track:{id}"), name: "Glass".into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() };
        let source = source_for(&track, true).unwrap();
        let base = bank().join(key_of(&source));
        for ext in ["audio", "ok", "id", "pick", "stale", "swap", "swapok", "swapid"] {
            let _ = std::fs::remove_file(base.with_extension(ext));
        }
        (turn, song, track, source, base)
    }

    fn whole_here_now(base: &std::path::Path, key: &str) {
        std::fs::write(base.with_extension("audio"), "the old version").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), "pkOldVersi1").unwrap();
        banked(|set| set.insert(key.to_owned()));
    }

    fn page(id: &str, fake: &str) {
        FAKE_PAGES.lock().unwrap().push((id.into(), fake.into()));
    }

    /// The old version's download in the middle of a search, which can't be cut short:
    /// the version picked doesn't wait for it, and isn't refused for it. (It waited five
    /// seconds, then said to try again in a moment.)
    #[test]
    fn a_version_picked_never_waits_for_the_old_ones_search() {
        let (_turn, _song, track, source, base) = begun("pickSearching00000001");
        let key = key_of(&source);
        let stuck = Arc::new(Cache { path: base.with_extension("audio"), ..Default::default() });
        ACTIVE.lock().unwrap().push((key.clone(), stuck.clone()));
        let began = Instant::now();
        assert_eq!(pick_now(&track, Some("pkNewVersi1".into())), Ok(()));
        assert!(began.elapsed() < Duration::from_millis(2500), "waited {:?}", began.elapsed());
        assert!(stuck.cancel.load(Ordering::Relaxed) && !ACTIVE.lock().unwrap().iter().any(|(k, _)| *k == key));
        assert_eq!(chosen(&key).as_deref(), Some("pkNewVersi1"));
    }

    /// One version chosen, and another right after it, before the first was written down:
    /// the second stays the choice, and what has come of it stays here.
    #[test]
    fn a_version_chosen_before_another_never_undoes_it() {
        let (_turn, _song, track, source, base) = begun("pickRapid000000000001");
        let key = key_of(&source);
        let (here, came) = std::sync::mpsc::channel();
        let (go, goes) = std::sync::mpsc::channel();
        *HOLD_PICK.lock().unwrap() = Some(("pkRapidOne1".into(), here, goes));
        let first = {
            let track = track.clone();
            std::thread::spawn(move || pick_now(&track, Some("pkRapidOne1".into())))
        };
        came.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(pick_now(&track, Some("pkRapidTwo2".into())), Ok(()));
        std::fs::write(base.with_extension("audio"), "the second version").unwrap();
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap(), Ok(()));
        assert_eq!(chosen(&key).as_deref(), Some("pkRapidTwo2"), "the older choice was written over the newer");
        assert!(!std::fs::read_to_string(base.with_extension("pick")).unwrap().contains("pkRapidOne1"));
        assert_eq!(std::fs::read_to_string(base.with_extension("audio")).ok().as_deref(), Some("the second version"), "the newer version's sound was deleted");
    }

    /// The turn is the one the listener chose in, whichever's work begins first.
    #[test]
    fn versions_are_chosen_in_the_listeners_order() {
        let (_turn, _song, track, source, _) = begun("pickInOrder0000000001");
        let (first, second) = (pick_version(&track), pick_version(&track));
        assert_eq!(use_version(&track, Some("pkOrderTwo2".into()), second), Ok(()));
        assert_eq!(use_version(&track, Some("pkOrderOne1".into()), first), Ok(()));
        assert_eq!(chosen(&key_of(&source)).as_deref(), Some("pkOrderTwo2"));
    }

    /// With all of the old version here, two chosen one right after the other: the first
    /// one's copy, still coming, is let go of, and the second's takes the song's place.
    #[test]
    fn a_version_still_coming_makes_way_for_the_next_one_chosen() {
        let (_turn, _song, track, source, base) = begun("pickMakesWay000000001");
        let key = key_of(&source);
        whole_here_now(&base, &key);
        page("pkWayOne001", &slowly(&["wait 5", "echo the first"]));
        page("pkWayTwo002", "echo the second");
        let first = {
            let track = track.clone();
            std::thread::spawn(move || pick_now(&track, Some("pkWayOne001".into())))
        };
        let began = Instant::now();
        while !FAKE_ASKED.lock().unwrap().iter().any(|p| p == "pkWayOne001") && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pick_now(&track, Some("pkWayTwo002".into())), Ok(()));
        assert_eq!(first.join().unwrap(), Ok(()), "the first has no news of its own");
        assert_eq!(std::fs::read_to_string(base.with_extension("audio")).unwrap().trim(), "the second");
        assert_eq!(chosen(&key).as_deref(), Some("pkWayTwo002"));
        assert!(!["swap", "swapid", "swapok", "stale"].iter().any(|ext| base.with_extension(ext).exists()));
    }

    /// A download has no file of its own until its first bytes: one let go of while it
    /// searches keeps nothing open where the version chosen puts its own.
    #[test]
    fn a_download_still_searching_has_no_file_open() {
        let (_turn, _song, _, _, _) = begun("pickNoFile00000000001");
        page("pkNoFileYet", &slowly(&["wait 1", "echo some audio"]));
        let source = Source::Video("pkNoFileYet".into(), None);
        let path = bank().join(key_of(&source)).with_extension("audio");
        let _ = std::fs::remove_file(&path);
        let cache = Arc::new(Cache { path: path.clone(), ..Default::default() });
        let job = {
            let cache = cache.clone();
            std::thread::spawn(move || fill_by(&cache, &source, false, &mut Vec::new()).is_some())
        };
        let began = Instant::now();
        while cache.proc.lock().unwrap().is_none() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cache.proc.lock().unwrap().is_some() && cache.bytes.load(Ordering::Relaxed) == 0);
        assert!(!path.exists(), "its file is there, held open, with nothing of it come");
        assert!(job.join().unwrap(), "{}", cache.why.lock().unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "some audio");
        // Let go of, what still comes of it never touches the file (another's by now).
        let late = Cache { path: path.clone(), ..Default::default() };
        late.cancel.store(true, Ordering::Relaxed);
        assert!(std::io::Write::write_all(&mut Sound::new(&late), b"late").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "some audio");
        let _ = std::fs::remove_file(&path);
    }

    /// Let go of while it searched, a download notes no upload and starts no yt-dlp.
    #[test]
    fn a_search_let_go_of_leaves_nothing_behind() {
        let (_turn, _song, _, source, base) = begun("pickGivenUp0000000001");
        let Source::Match(query, secs, _, mark) = &source else { panic!("not a match") };
        drop(kept_anew(&match_name(query, *secs, *mark), |_: &Vec<String>| false, || vec!["pkGivenUp01".to_owned()]));
        page("pkGivenUp01", "echo some audio");
        let went = download(&source, true, true, None, &mut Vec::new(), None, &|| true);
        assert!(matches!(went, Err(NotAsked::Passed)));
        assert!(!base.with_extension("id").exists());
        assert!(!FAKE_ASKED.lock().unwrap().iter().any(|p| p == "pkGivenUp01"));
        let _ = std::fs::remove_file(kept_file(&match_name(query, *secs, *mark)));
    }

    /// With all of the old version here, the one picked comes as a song being played
    /// does: at once, though the bank's own downloads have every place.
    #[test]
    fn a_version_picked_goes_before_the_banks_downloads() {
        let (_turn, _song, track, source, base) = begun("pickPlaces00000000001");
        let key = key_of(&source);
        whole_here_now(&base, &key);
        page("pkPlacesNew", "echo the new version");
        BACKGROUND_GATE.store(true, Ordering::Relaxed);
        let places: Vec<_> = (0..crate::jobs::BACKGROUND_DOWNLOADS).map(|_| crate::jobs::background_slot(&|| false, Duration::from_secs(20))).collect();
        assert!(places.iter().all(Option::is_some));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(pick_now(&track, Some("pkPlacesNew".into()))));
        let came = rx.recv_timeout(Duration::from_secs(15));
        drop(places);
        BACKGROUND_GATE.store(false, Ordering::Relaxed);
        assert_eq!(came, Ok(Ok(())), "waited behind the bank's downloads");
        assert_eq!(std::fs::read_to_string(base.with_extension("audio")).unwrap().trim(), "the new version");
    }

    /// A version got ready is the song's only once picked: the window closed without
    /// picking it, the song plays as it did.
    #[test]
    fn a_version_got_ready_is_played_only_if_picked() {
        let (_turn, _song, track, source, base) = begun("pickOnlyIfPicked00001");
        let key = key_of(&source);
        let said = std::env::temp_dir().join(format!("noobify-picker-{}.json", std::process::id()));
        std::fs::write(&said, r#"{"id":"pkReadyOne1","url":"http://127.0.0.1:9/x","protocol":"https","filesize":9}"#).unwrap();
        address::FAKE.lock().unwrap().push(("pkReadyOne1".into(), format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, said.display())));
        assert!(address::prepare_version(&source, "pkReadyOne1", &|| true));
        assert!(address::known_of(&key, "pkReadyOne1"));
        assert!(!address::ready(&source), "another version's sound would be played for the song");
        std::fs::write(base.with_extension("pick"), "pkReadyOne1").unwrap();
        CHOSEN.lock().unwrap().retain(|(k, _)| *k != key);
        assert!(address::ready(&source));
        assert!(can_pick(&track));
        let _ = std::fs::remove_file(said);
    }

    /// The yt-dlp waiting while the window is open sends the version picked; for no
    /// other song; and closed without picking, it is ended.
    #[cfg(unix)]
    #[test]
    fn the_spare_sends_the_version_picked_and_ends_with_the_window() {
        let (_turn, _song, track, source, base) = begun("pickSpare000000000001");
        *spare::FAKE.lock().unwrap() = Some(("read page; echo \"sent $page\"".into(), "<".into(), ">".into()));
        let waits = |key: &str| {
            let began = Instant::now();
            while !spare::waiting(key) && began.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
            }
            spare::waiting(key)
        };
        let key = key_of(&source);
        let window = open(&track);
        assert!(window.is_some() && waits(&key));
        assert!(spare::take("another song", "pkSpareNew1", true).is_none());
        picked("pkSpareNew1");
        drop(window);
        assert_eq!(pick_now(&track, Some("pkSpareNew1".into())), Ok(()));
        let cache = ensure_for(source.clone(), true, true);
        let began = Instant::now();
        while !cache.done.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read_to_string(base.with_extension("audio")).unwrap().trim(), "sent <pkSpareNew1>");
        // Closed, nothing picked.
        let window = open(&track);
        assert!(waits(&key));
        drop(window);
        let began = Instant::now();
        while spare::waiting(&key) && began.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!spare::waiting(&key), "left waiting with the window closed");
        *spare::FAKE.lock().unwrap() = None;
    }

    /// Versions tried one after another (a third within a minute), or YouTube asked a lot
    /// already: nothing more is got ready beside what is played.
    #[test]
    fn nothing_is_got_ready_while_youtube_is_asked_a_lot() {
        assert!(!sheds(Pace::Calm, 0) && !sheds(Pace::Calm, SWITCHES));
        assert!(sheds(Pace::Calm, SWITCHES + 1) && sheds(Pace::Busy, 0));
        let (_turn, _song, track, _source, _base) = begun("pickShedding000000001");
        let window = open(&track);
        let wanted = || PICKING.lock().unwrap().as_ref().map(|p| p.wanted.len());
        // (What the tests before this one asked is no part of it.)
        ASKS.lock().unwrap().clear();
        PICKS.lock().unwrap().clear();
        for id in ["pkShedOne01", "pkShedTwo02", "pkShedThr03"] {
            picked(id);
            PICKING.lock().unwrap().as_mut().unwrap().picked = None;
        }
        likely(vec!["pkShedFor04".into()]);
        assert_eq!(wanted(), Some(0), "one was got ready after three picks in a minute");
        PICKS.lock().unwrap().clear();
        ASKS.lock().unwrap().clear();
        likely(vec!["pkShedFor04".into()]);
        assert_eq!(wanted(), Some(1));
        drop(window);
    }
}
