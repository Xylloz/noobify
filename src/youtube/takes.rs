//! Another take of a song (a remix, a slowed-down or live one), when YouTube limits
//! noobify and that is all SoundCloud has of it. It used to be played by itself, and
//! "Headlock" came out hardstyle; now it is offered by its own title and uploader, and
//! played only when the listener asks for it.
//!
//! It is never the song: it is fetched into a file of its own (`.take`), and nothing of
//! the bank's is written for it, neither the song's audio nor that it is whole (`.ok`),
//! where it came from (`.id`) or that the listener chose it (`.pick`). It is forgotten as
//! soon as YouTube answers or any audio of the song's own is here.

use super::*;

/// A take, as SoundCloud has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub uri: String,
    pub title: String,
    pub uploader: String,
}

impl Take {
    /// "Headlock (Hardstyle) — someone": what is played, before it is.
    pub fn words(&self) -> String {
        if self.uploader.is_empty() { self.title.clone() } else { format!("{} \u{2014} {}", self.title, self.uploader) }
    }
}

struct Offer {
    /// The song's key in the bank.
    key: String,
    take: Take,
    /// The listener asked for it.
    chosen: bool,
    /// Its sound, once fetched.
    cache: Option<Arc<Cache>>,
}

impl Offer {
    /// Nobody waits for it any more: what is still coming of it stops coming (a yt-dlp of
    /// its own at once, not at its next word: see `let_go`). But for one being listened to
    /// this moment, which plays on to its end.
    fn stop(&self) {
        let Some(cache) = self.cache.as_ref().filter(|_| !streaming(&self.key)) else { return };
        cache.cancel.store(true, Ordering::Relaxed);
        if let Some(child) = cache.proc.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            crate::procs::kill(child);
        }
    }
}

static OFFERS: Mutex<Vec<Offer>> = Mutex::new(Vec::new());

fn offers() -> std::sync::MutexGuard<'static, Vec<Offer>> {
    OFFERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// SoundCloud has nothing but `take` for the song with this key.
pub(super) fn offer_take(key: &str, take: Take) {
    let mut all = offers();
    if all.iter().any(|o| o.key == key && o.take == take) {
        return;
    }
    let mut gone: Vec<Offer> = all.extract_if(.., |o| o.key == key).collect();
    all.push(Offer { key: key.to_owned(), take, chosen: false, cache: None });
    // (The last few songs tried: an offer is looked at while its song is the one on.)
    if all.len() > 50 {
        gone.push(all.remove(0));
    }
    drop(all);
    gone.iter().for_each(Offer::stop);
}

/// Whether the song's own audio, or its record's from SoundCloud, is here to be played:
/// marked to be looked at again (`.stale`) or not. Read from the bank's notes, not from
/// what is remembered of them.
fn has_its_own(key: &str) -> bool {
    let base = bank().join(key);
    here_now(key) || base.with_extension("ok").exists() || base.with_extension("swapok").exists()
}

/// Forgets the take of this song unless YouTube still refuses and nothing of its own is
/// here; what is left of it then.
fn still<R>(key: &str, f: impl FnOnce(&mut Offer) -> R) -> Option<R> {
    let mut all = offers();
    let at = all.iter().position(|o| o.key == key)?;
    if !refused() || has_its_own(key) {
        let gone = all.remove(at);
        drop(all);
        gone.stop();
        let _ = std::fs::remove_file(file(key));
        return None;
    }
    Some(f(&mut all[at]))
}

/// The take offered for this song now.
pub fn take_offered(track: &Track) -> Option<Take> {
    if offers().is_empty() {
        return None;
    }
    still(&key_of(&source_for(track, true)?), |o| o.take.clone())
}

/// The listener asked for the take offered for this song: it is what plays when the song
/// is next started. False when none is offered any more.
pub fn choose_take(track: &Track) -> bool {
    source_for(track, true).and_then(|s| still(&key_of(&s), |o| o.chosen = true)).is_some()
}

/// Whether what plays of this song is a take asked for.
pub fn take_playing(track: &Track) -> bool {
    !offers().is_empty() && source_for(track, true).is_some_and(|s| still(&key_of(&s), |o| o.chosen).unwrap_or(false))
}

/// The take to play for the song with this key: one asked for, and still wanted.
pub(super) fn taken(key: &str) -> Option<Take> {
    still(key, |o| o.chosen.then(|| o.take.clone())).flatten()
}

fn file(key: &str) -> std::path::PathBuf {
    bank().join(format!("{}.take", clean(key)))
}

/// Whether this is a take's sound rather than a song's.
pub(super) fn is_one(cache: &Cache) -> bool {
    cache.path.extension().is_some_and(|x| x == "take")
}

/// The sound of `take`, fetched from SoundCloud (once: played again, it is here).
pub(super) fn ensure(key: &str, take: &Take, listener: bool) -> Arc<Cache> {
    let here = |c: &Arc<Cache>| !c.cancel.load(Ordering::Relaxed) && (!c.done.load(Ordering::Relaxed) || c.whole.load(Ordering::Relaxed) && c.path.exists());
    if let Some(cache) = offers().iter().find(|o| o.key == key && o.take == *take).and_then(|o| o.cache.clone()).filter(here) {
        promote(&cache, listener);
        return cache;
    }
    make_bank();
    let cache = Arc::new(Cache { path: file(key), ..Default::default() });
    promote(&cache, listener);
    if let Some(o) = offers().iter_mut().find(|o| o.key == key) {
        o.cache = Some(cache.clone());
    }
    let (job, key, source) = (cache.clone(), key.to_owned(), Source::Video(take.uri.clone(), None));
    crate::pool::spawn(move || {
        if !held_off(&source) && !job.cancel.load(Ordering::Relaxed) {
            fill(&job, &source, true);
        }
        // (Its file couldn't go while it was being written, on Windows. Another take's of
        // the same song by now, it is left.)
        if job.cancel.load(Ordering::Relaxed) && !offers().iter().any(|o| o.key == key) {
            let _ = std::fs::remove_file(&job.path);
        }
        if job.bytes.load(Ordering::Relaxed) == 0 {
            let mut why = job.why.lock().unwrap();
            if why.is_empty() {
                *why = if held_off(&source) { crate::limits::words("SoundCloud", crate::limits::SOUNDCLOUD.minutes()) } else { SOUND_EMPTY.into() };
            }
        }
        job.done.store(true, Ordering::Relaxed);
    });
    cache
}

/// YouTube answers again: every offer is over, what was fetched for one goes, and what
/// still comes for one stops (the one being played plays on from the file it has open).
pub(super) fn clear() {
    let gone: Vec<Offer> = offers().drain(..).collect();
    gone.iter().for_each(Offer::stop);
    for entry in std::fs::read_dir(bank()).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|x| x == "take") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// An offer for looking at (`--demo --offer-take`).
pub fn demo(track: &Track, title: &str, uploader: &str) {
    if let Some(source) = source_for(track, true) {
        offer_take(&key_of(&source), Take { uri: "soundcloud:1".into(), title: title.into(), uploader: uploader.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{YOUTUBE_MEDIA, tests as gates};

    const TAKE: &str = "soundcloud:770001";

    fn offered(id: &str) -> (Track, Source, String) {
        make_bank();
        let track = Track { uri: format!("youtube:{id}"), name: "Headlock".into(), artists: "Imogen Heap".into(), duration_ms: 216_000, ..Default::default() };
        let source = source_for(&track, true).unwrap();
        let key = key_of(&source);
        offer_take(&key, Take { uri: TAKE.into(), title: "Headlock (Hardstyle)".into(), uploader: "someone".into() });
        (track, source, key)
    }

    fn put(key: &str, ext: &str, what: &str) {
        std::fs::write(bank().join(key).with_extension(ext), what).unwrap();
    }

    fn there(key: &str, ext: &str) -> Option<String> {
        std::fs::read_to_string(bank().join(key).with_extension(ext)).ok()
    }

    /// Runs `f` with every download answered by SoundCloud's "take".
    fn sending<R>(f: impl FnOnce() -> R) -> R {
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo a take".into());
        let out = f();
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        out
    }

    fn done(cache: &Arc<Cache>) {
        let begun = std::time::Instant::now();
        while !cache.done.load(Ordering::Relaxed) && begun.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cache.done.load(Ordering::Relaxed), "it never came");
    }

    /// Offered is not played: started, the song without audio is still the song, until the
    /// listener asks for the take. That is fetched beside the bank, which keeps nothing.
    #[test]
    fn a_take_plays_only_when_asked_for_and_is_never_kept_as_the_song() {
        let _lock = gates::lock();
        gates::hold(&YOUTUBE_MEDIA);
        gates::open(&crate::limits::SOUNDCLOUD);
        let (track, source, key) = offered("takeasked01");
        assert_eq!(take_offered(&track).unwrap().words(), "Headlock (Hardstyle) \u{2014} someone");
        assert!(taken(&key).is_none() && !take_playing(&track), "played unasked");
        assert!(choose_take(&track) && take_playing(&track));
        let cache = sending(|| {
            let cache = ensure_as(source.clone(), true, true, false);
            done(&cache);
            cache
        });
        assert!(is_one(&cache) && cache.whole.load(Ordering::Relaxed), "{:?} {:?}", cache.path, cache.why.lock().unwrap());
        assert!(there(&key, "take").is_some_and(|s| s.contains("a take")));
        for ext in ["audio", "ok", "id", "pick", "temp", "q", "swap", "swapok"] {
            assert!(there(&key, ext).is_none(), ".{ext} was written for a take");
        }
        assert!(!is_banked(&track) && !is_own(&track));
        // Played again, it isn't fetched again; and the bank fetching the song isn't given it.
        assert!(Arc::ptr_eq(&cache, &ensure_as(source, true, true, false)));
        assert!(SENT.lock().unwrap().iter().filter(|(k, _)| k == "sc_770001").count() <= 1);
        gates::open(&YOUTUBE_MEDIA);
        clear();
    }

    /// The song's own audio is here, looked at again later or not: it plays as it is,
    /// limited or not, whatever was offered or asked for.
    #[test]
    fn the_songs_own_audio_always_plays_over_a_take() {
        let _lock = gates::lock();
        for (id, stale, pick) in [("takebanked1", false, false), ("takebanked2", true, false), ("takebanked3", false, true), ("takebanked4", true, true)] {
            gates::hold(&YOUTUBE_MEDIA);
            let (track, source, key) = offered(id);
            assert!(choose_take(&track));
            put(&key, "audio", "the record");
            put(&key, "ok", "");
            if stale {
                put(&key, "stale", "");
            }
            if pick {
                put(&key, "pick", "takepicked1");
                put(&key, "id", "takepicked1");
            }
            banked(|set| set.insert(key.clone()));
            let cache = ensure_as(source, true, true, false);
            assert!(cache.path.extension().is_some_and(|x| x == "audio") && cache.done.load(Ordering::Relaxed), "{id}: {:?}", cache.path);
            assert_eq!(there(&key, "audio").as_deref(), Some("the record"), "{id}");
            assert_eq!(there(&key, "pick").is_some(), pick);
            assert!(cache.why.lock().unwrap().is_empty(), "{id}: held back by the limit");
            assert!(take_offered(&track).is_none() && !take_playing(&track) && !choose_take(&track), "{id}: still offered");
        }
        gates::open(&YOUTUBE_MEDIA);
        clear();
    }

    /// YouTube answers: the take is forgotten at once, by the limit's own end and before it
    /// is told of too, and the song is its own again.
    #[test]
    fn a_take_is_over_the_moment_youtube_answers() {
        let _lock = gates::lock();
        for told in [false, true] {
            gates::hold(&YOUTUBE_MEDIA);
            let (track, _, key) = offered("takelifted1");
            assert!(choose_take(&track));
            put(&key, "take", "a take");
            gates::open(&YOUTUBE_MEDIA);
            if told {
                clear();
                assert!(there(&key, "take").is_none());
            }
            assert!(taken(&key).is_none() && take_offered(&track).is_none(), "told: {told}");
            assert!(there(&key, "take").is_none());
            // Limited again later, it isn't taken up again unasked.
            gates::hold(&YOUTUBE_MEDIA);
            assert!(taken(&key).is_none() && take_offered(&track).is_none());
        }
        gates::open(&YOUTUBE_MEDIA);
    }

    /// What is still coming when YouTube answers stops coming, and leaves nothing behind;
    /// one that is being listened to comes on to its end.
    #[test]
    fn a_take_still_coming_stops_once_youtube_answers() {
        let _lock = gates::lock();
        for (told, heard) in [(true, false), (false, false), (true, true)] {
            gates::hold(&YOUTUBE_MEDIA);
            gates::open(&crate::limits::SOUNDCLOUD);
            let (track, _, key) = offered("takecoming1");
            assert!(choose_take(&track));
            let coming = Arc::new(Cache { path: file(&key), ..Default::default() });
            offers().iter_mut().find(|o| o.key == key).unwrap().cache = Some(coming.clone());
            let _heard = heard.then(|| Streaming::hold(key.clone()));
            gates::open(&YOUTUBE_MEDIA);
            if told { clear() } else { assert!(take_offered(&track).is_none()) }
            assert_eq!(coming.cancel.load(Ordering::Relaxed), !heard, "told: {told}, heard: {heard}");
            assert!(offers().iter().all(|o| o.key != key));
        }
        // Another offered in its place: the first is waited for by nobody.
        gates::hold(&YOUTUBE_MEDIA);
        let (_, _, key) = offered("takecoming2");
        let first = Arc::new(Cache { path: file(&key), ..Default::default() });
        offers().iter_mut().find(|o| o.key == key).unwrap().cache = Some(first.clone());
        offer_take(&key, Take { uri: "soundcloud:770002".into(), title: "Headlock (Slowed)".into(), uploader: "someone".into() });
        assert!(first.cancel.load(Ordering::Relaxed));
        gates::open(&YOUTUBE_MEDIA);
        clear();
    }

    /// The version the listener picked came while a take was asked for: it plays.
    #[test]
    fn a_version_picked_ends_the_take() {
        let _lock = gates::lock();
        gates::hold(&YOUTUBE_MEDIA);
        let (track, source, key) = offered("takeswap001");
        assert!(choose_take(&track) && taken(&key).is_some());
        put(&key, "swap", "the version picked");
        put(&key, "swapid", "takepicked2");
        put(&key, "swapok", "");
        assert!(taken(&key).is_none(), "the take went on over the version picked");
        assert!(swapped(&key));
        let cache = ensure_as(source, true, true, false);
        assert_eq!(std::fs::read_to_string(&cache.path).unwrap(), "the version picked");
        assert!(take_offered(&track).is_none());
        gates::open(&YOUTUBE_MEDIA);
    }
}
