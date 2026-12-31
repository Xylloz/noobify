//! Updates from a look to what is ready to install, with a server of the test's own in
//! place of noobify's downloads: what the listener asks for is what is had, whatever else
//! was under way. Each test runs as an installed copy of a version it says (`tests::HERE`).

use super::tests::{EXPERIMENTAL_LOCK, HERE, signed};
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

type Hook = Arc<dyn Fn(&mut std::net::TcpStream) + Send + Sync>;

#[derive(Clone)]
struct Page {
    body: Vec<u8>,
    etag: String,
    /// Sent halfway, then this, then the rest.
    halfway: Option<Hook>,
}

#[derive(Default)]
struct Shelf {
    pages: HashMap<String, Page>,
    /// Every request: its path, its `If-None-Match`, and how many bytes of body it got.
    asked: Vec<(String, String, usize)>,
    /// Everything is answered with 503.
    down: bool,
}

/// noobify's downloads as a test has them.
struct Site {
    base: &'static str,
    shelf: Arc<Mutex<Shelf>>,
    /// Whether experimental updates were on before it.
    was_early: bool,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Site {
    fn drop(&mut self) {
        HERE.set(None);
        // (Whatever of it is still at work is over.)
        drop(Job::asked());
        choose(follow);
        early_updates(self.was_early);
        set(State::Off);
    }
}

/// Turns experimental updates on or off, for `experimental_on` alone; whether they were on.
fn early_updates(on: bool) -> bool {
    let was = experimental_on();
    EXPERIMENTAL.get().unwrap().store(on, Ordering::Relaxed);
    was
}

fn setup_bytes(version: &str) -> Vec<u8> {
    format!("setup {version} ").repeat(20_000).into_bytes()
}

impl Site {
    fn open(running: &'static str, early: bool, auto: bool) -> Site {
        let turn = EXPERIMENTAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base: &'static str = format!("http://127.0.0.1:{}", server.local_addr().unwrap().port()).leak();
        let shelf = Arc::new(Mutex::new(Shelf::default()));
        let has = shelf.clone();
        std::thread::spawn(move || {
            for stream in server.incoming().flatten() {
                let has = has.clone();
                std::thread::spawn(move || serve(stream, &has));
            }
        });
        HERE.set(Some((format!("{base}/latest.json").leak(), running)));
        set(State::Unchecked);
        *WATCH.lock().unwrap() = Watch::default();
        LATER.lock().unwrap().clear();
        *BACK_FAILED.lock().unwrap() = None;
        *TO_SAY.lock().unwrap() = None;
        APPLY.store(false, Ordering::SeqCst);
        *HELD.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(folder());
        let was_early = early_updates(early);
        choose(|c| {
            follow(c);
            (c.update_experimental, c.update_auto, c.update_seen, c.update_retry) = (early, auto, None, Retry::default());
            c.update_blocked.clear();
        });
        Site { base, shelf, was_early, _turn: turn }
    }

    fn manifest(&self, version: &str) -> Manifest {
        let sha256 = format!("{:x}", Sha256::digest(setup_bytes(version)));
        signed(Manifest { version: version.into(), url: format!("{}/v{version}/Noobify-{version}-setup.exe", self.base), sha256, notes: format!("What {version} brings."), ..Default::default() })
    }

    fn put(&self, path: &str, body: Vec<u8>) {
        let etag = format!("\"{:x}\"", Sha256::digest(&body));
        self.shelf.lock().unwrap().pages.insert(path.to_owned(), Page { body, etag, halfway: None });
    }

    /// Puts out `versions`, as release.sh does: the last stable and the last experimental
    /// one are the newest.
    fn release(&self, versions: &[&str]) {
        let mut list = Vec::new();
        for v in versions {
            let m = self.manifest(v);
            let json = serde_json::to_vec(&m).unwrap();
            self.put(&format!("/v{v}/manifest.json"), json.clone());
            self.put(&format!("/v{v}/Noobify-{v}-setup.exe"), setup_bytes(v));
            self.put(if experimental(v) { "/latest-experimental.json" } else { "/latest.json" }, json);
            list.push(serde_json::json!({ "version": v, "url": m.url, "sha256": m.sha256, "prerelease": experimental(v) }));
        }
        self.put("/releases.json", serde_json::to_vec(&serde_json::json!({ "releases": list })).unwrap());
    }

    fn halfway(&self, version: &str, hook: impl Fn(&mut std::net::TcpStream) + Send + Sync + 'static) {
        self.shelf.lock().unwrap().pages.get_mut(&format!("/v{version}/Noobify-{version}-setup.exe")).unwrap().halfway = Some(Arc::new(hook));
    }

    fn down(&self, down: bool) {
        self.shelf.lock().unwrap().down = down;
    }

    fn fetched(&self, version: &str) -> usize {
        let path = format!("/v{version}/Noobify-{version}-setup.exe");
        self.shelf.lock().unwrap().asked.iter().filter(|a| a.0 == path).count()
    }

    /// noobify opened as `version`, with the settings as they are, up to its first look.
    fn reopened(&self, version: &'static str) {
        HERE.set(HERE.get().map(|(source, _)| (source, version)));
        *CHOICE.lock().unwrap() = None;
        *WATCH.lock().unwrap() = Watch::default();
        set(State::Unchecked);
        tidy();
        self.poll();
    }

    fn poll(&self) {
        let job = Job::idle().expect("nothing under way");
        work(&job, Why::Poll, state());
    }

    /// What `finish` writes as setup is started for what is ready, setup then having done
    /// nothing.
    fn setup_ran(&self) {
        let State::Ready(m) = state() else { panic!("{:?}", state()) };
        let hold = if chosen_next() { m.version.clone() } else { String::new() };
        config::update(|c| (c.update_retry, c.update_hold) = (c.update_retry.failed(&m.version, crate::now_secs(), true), hold));
    }
}

fn serve(mut stream: std::net::TcpStream, shelf: &Mutex<Shelf>) {
    let (mut asked, mut buf) = (Vec::new(), [0u8; 4096]);
    while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf) {
            Ok(n) if n > 0 => asked.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    let asked = String::from_utf8_lossy(&asked).into_owned();
    let path = asked.split(' ').nth(1).unwrap_or_default().to_owned();
    let known = asked.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))).map(|(_, v)| v.trim().to_owned()).unwrap_or_default();
    let (page, down) = {
        let s = shelf.lock().unwrap();
        (s.pages.get(&path).cloned(), s.down)
    };
    let (status, page) = match page {
        _ if down => ("503 Down", None),
        Some(p) if p.etag == known => ("304 Not Modified", None),
        Some(p) => ("200 OK", Some(p)),
        None => ("404 Not Found", None),
    };
    let body = page.as_ref().map(|p| p.body.clone()).unwrap_or_default();
    shelf.lock().unwrap().asked.push((path, known, body.len()));
    let etag = page.as_ref().map(|p| format!("ETag: {}\r\n", p.etag)).unwrap_or_default();
    let _ = stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n{etag}Connection: close\r\n\r\n", body.len()).as_bytes());
    let (first, rest) = body.split_at(body.len() / 2);
    let _ = stream.write_all(first);
    if let Some(hook) = page.and_then(|p| p.halfway) {
        let _ = stream.flush();
        hook(&mut stream);
    }
    let _ = stream.write_all(rest);
}

fn ready() -> String {
    match state() {
        State::Ready(m) => m.version,
        other => format!("{other:?}"),
    }
}

fn shown() -> Option<(String, Act)> {
    banner().map(|b| (b.version, b.act))
}

/// Whether nothing half fetched is left behind.
fn no_parts() -> bool {
    std::fs::read_dir(folder()).unwrap().flatten().all(|f| f.path().extension().is_none_or(|e| e != "part"))
}

/// A beta tester with the next beta ready turns experimental updates off: the stable
/// version is fetched and offered at once, with "Update automatically" on all along.
#[test]
fn stable_is_had_with_automatic_updates_on() {
    for auto in [true, false] {
        let site = Site::open("0.6.0-beta.5", true, auto);
        site.release(&["0.5.9", "0.6.0-beta.6"]);
        site.poll();
        if !auto {
            assert!(matches!(state(), State::Available(_)));
            download_now();
        }
        assert_eq!(ready(), "0.6.0-beta.6");
        assert_eq!(shown(), Some(("0.6.0-beta.6".into(), Act::Restart)));
        set_experimental(false);
        assert_eq!(ready(), "0.5.9");
        assert_eq!(shown(), Some(("0.5.9".into(), Act::Switch)));
        assert_eq!(config::load().update_auto, auto);
        // Nothing found later takes it away, and on the stable version nothing goes back.
        site.release(&["0.5.9", "0.6.0-beta.7"]);
        site.poll();
        assert_eq!((ready().as_str(), site.fetched("0.6.0-beta.7")), ("0.5.9", 0));
        site.reopened("0.5.9");
        assert_eq!(state(), State::Current);
    }
}

/// The same while the beta is still arriving: that download ends there, and is not what
/// is offered once it would have been done.
#[test]
fn a_switch_ends_the_download_under_way() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.9", "0.6.0-beta.6"]);
    let here = HERE.get();
    let (tx, rx) = mpsc::channel();
    site.halfway("0.6.0-beta.6", move |_| {
        HERE.set(here);
        assert!(matches!(state(), State::Downloading(..)));
        set_experimental(false);
        tx.send(ready()).unwrap();
    });
    site.poll();
    assert_eq!(rx.recv_timeout(Duration::from_secs(20)).unwrap(), "0.5.9");
    assert_eq!(ready(), "0.5.9");
    assert!(no_parts() && !installer("0.6.0-beta.6").unwrap().exists());
    assert!(config::load().update_retry.version.is_empty(), "nothing failed");
}

/// Refused betas stay refused: not put back when the look after the switch fails, nor
/// taken from what an earlier look found when noobify next opens.
#[test]
fn a_beta_turned_down_is_not_offered_again() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.9", "0.6.0-beta.6"]);
    site.poll();
    assert_eq!(ready(), "0.6.0-beta.6");
    site.down(true);
    set_experimental(false);
    assert!(matches!(state(), State::Failed(_)), "{:?}", state());
    consider(&Job::asked(), config::load().update_seen.unwrap(), Why::Poll);
    assert_eq!(state(), State::Current);
    site.down(false);
    site.poll();
    assert_eq!(ready(), "0.5.9");
}

/// On, the switch fetches the experimental version even with automatic updates off.
#[test]
fn experimental_updates_turned_on_fetch_one() {
    let site = Site::open("0.5.9", false, false);
    site.release(&["0.5.9", "0.6.0-beta.6"]);
    site.poll();
    assert_eq!(state(), State::Current);
    set_experimental(true);
    assert_eq!((ready().as_str(), shown().unwrap().1), ("0.6.0-beta.6", Act::Switch));
}

/// A version chosen with everything left on: it is fetched whatever was ready, stays once
/// it runs, and newer ones are offered, dismissed one by one, and taken when asked for.
#[test]
fn a_version_chosen_stays_until_another_is_asked_for() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.8", "0.5.9", "0.6.0-beta.5"]);
    site.release(&["0.5.8", "0.5.9", "0.6.0-beta.5", "0.6.0-beta.6"]);
    site.poll();
    assert_eq!(ready(), "0.6.0-beta.6");
    switch_to("0.5.9");
    assert_eq!((ready().as_str(), shown().unwrap().1), ("0.5.9", Act::Switch));
    let cfg = config::load();
    assert_eq!((cfg.pinned_version.as_str(), cfg.update_experimental, cfg.update_auto), ("0.5.9", true, true));
    site.poll();
    assert_eq!(ready(), "0.5.9", "a look by itself leaves it");
    // It runs now. The newer beta is only told of.
    let before = site.fetched("0.6.0-beta.6");
    site.reopened("0.5.9");
    assert_eq!(config::load().update_hold, "0.5.9", "an older noobify holds it too");
    for _ in 0..3 {
        site.poll();
        assert!(matches!(state(), State::Held(_)), "{:?}", state());
    }
    set_auto(true);
    assert!(matches!(state(), State::Held(_)));
    assert_eq!(site.fetched("0.6.0-beta.6"), before);
    assert_eq!(shown(), Some(("0.6.0-beta.6".into(), Act::Newer)));
    dismiss("0.6.0-beta.6");
    assert_eq!(shown(), None);
    site.reopened("0.5.9");
    assert_eq!(shown(), None, "dismissed for good");
    set_older(Older::Found(Vec::new()));
    site.poll();
    assert_eq!(older_versions(), Older::Found(Vec::new()));
    site.release(&["0.5.8", "0.5.9", "0.6.0-beta.5", "0.6.0-beta.6", "0.6.0-beta.7"]);
    site.poll();
    assert_eq!(shown(), Some(("0.6.0-beta.7".into(), Act::Newer)));
    assert_eq!(older_versions(), Older::Unasked, "there is another to choose");
    assert_eq!(site.fetched("0.6.0-beta.7"), 0);
    // "Update": the choice is over.
    resume();
    assert_eq!((ready().as_str(), shown().unwrap().1), ("0.6.0-beta.7", Act::Switch));
    let cfg = config::load();
    assert!(cfg.pinned_version.is_empty() && cfg.update_hold.is_empty() && cfg.dismissed_version.is_empty());
    site.reopened("0.6.0-beta.7");
    site.release(&["0.5.9", "0.6.0-beta.7", "0.6.0-beta.8"]);
    site.poll();
    assert_eq!((ready().as_str(), shown().unwrap().1), ("0.6.0-beta.8", Act::Restart));
}

#[test]
fn following_the_latest_ends_a_choice() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.8", "0.5.9", "0.6.0-beta.6"]);
    switch_to("0.5.8");
    site.reopened("0.5.8");
    assert!(pinned_here() && matches!(state(), State::Held(_)));
    latest();
    assert!(!pinned_here());
    assert_eq!(ready(), "0.6.0-beta.6");
    // Chosen over a newer beta, a newer stable one is had too.
    switch_to("0.5.9");
    assert_eq!(ready(), "0.5.9");
    // Off, experimental updates leave a stable version chosen where it is.
    site.reopened("0.5.9");
    set_experimental(false);
    assert!(pinned_here());
    site.release(&["0.5.8", "0.5.9", "0.5.10"]);
    site.poll();
    assert_eq!(shown(), Some(("0.5.10".into(), Act::Newer)));
    // On, they are asking for one.
    set_experimental(true);
    assert!(!pinned_here());
}

/// Closed before it was installed, or cut off while it was fetched, a version chosen is
/// still the one chosen.
#[test]
fn a_choice_outlasts_noobify_closing_and_the_internet_going() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.9", "0.6.0-beta.6"]);
    site.down(true);
    switch_to("0.5.9");
    assert!(matches!(state(), State::Failed(_)));
    assert_eq!(said().is_some(), back_failed().is_some());
    site.down(false);
    back_online();
    assert!(WATCH.lock().unwrap().due(crate::now_secs(), retry_at()));
    site.reopened("0.6.0-beta.5");
    assert_eq!((ready().as_str(), site.fetched("0.6.0-beta.6")), ("0.5.9", 0));
    assert_eq!(back_failed(), None);
    // Its setup doesn't install it: said, tried again, and never the beta instead.
    site.setup_ran();
    site.reopened("0.6.0-beta.5");
    assert!(matches!(state(), State::Failed(_)), "{:?}", state());
    assert_eq!(back_failed().unwrap().version, "0.5.9");
    config::update(|c| c.update_retry.next = 0);
    site.poll();
    assert_eq!((ready().as_str(), site.fetched("0.6.0-beta.6")), ("0.5.9", 0));
    // "Stay on this version" after all: updates as before.
    stay();
    assert_eq!(ready(), "0.6.0-beta.6");
    assert!(config::load().pinned_version.is_empty());
}

/// A version whose manifest isn't noobify's own is refused, said, and no longer chosen;
/// a choice made before it stands.
#[test]
fn a_version_refused_leaves_things_as_they_were() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.7", "0.5.9", "0.6.0-beta.6"]);
    site.put("/v0.5.7/manifest.json", serde_json::to_vec(&Manifest { signature: String::new(), ..site.manifest("0.5.7") }).unwrap());
    switch_to("0.5.7");
    assert!(back_failed().unwrap().why.contains("noobify's own"), "{:?}", back_failed());
    assert_eq!((ready().as_str(), site.fetched("0.5.7")), ("0.6.0-beta.6", 0));
    switch_to("0.5.9");
    site.reopened("0.5.9");
    switch_to("0.5.7");
    assert!(pinned_here() && matches!(state(), State::Held(_)), "{:?}", state());
}

/// A version chosen before is the one chosen again when the switch away from it comes to
/// nothing, setup having been started or not, and however many were picked meanwhile.
#[test]
fn a_switch_that_failed_gives_back_the_choice_before_it() {
    for (setup, then) in [(true, None), (false, None), (true, Some("0.5.7")), (false, Some("0.5.7"))] {
        let site = Site::open("0.6.0-beta.5", true, true);
        site.release(&["0.5.7", "0.5.8", "0.5.9", "0.6.0-beta.6"]);
        switch_to("0.5.8");
        site.reopened("0.5.8");
        assert!(pinned_here());
        switch_to("0.5.9");
        if let Some(then) = then {
            switch_to(then);
        }
        assert_eq!(ready(), then.unwrap_or("0.5.9"));
        if setup {
            site.setup_ran();
        }
        site.reopened("0.5.8");
        assert!(!pinned_here() && chosen_next());
        stay();
        assert!(pinned_here() && matches!(state(), State::Held(_)), "{setup} {then:?}: {:?}", state());
        assert_eq!(site.fetched("0.6.0-beta.6"), 0);
        assert_eq!(config::load().update_hold, "0.5.8", "an older noobify holds it too");
        site.reopened("0.5.8");
        assert!(pinned_here());
        // One that did go through leaves nothing of the choice before it.
        switch_to("0.5.9");
        site.reopened("0.5.9");
        switch_to("0.5.7");
        site.reopened("0.5.9");
        stay();
        assert!(settled(&choice(), "0.5.9"));
        latest();
        switch_to("0.5.7");
        stay();
        assert!(choice() == Choice::default() && ready() == "0.6.0-beta.6");
    }
}

/// While a version refused is being let go of, no other can be picked: it is all written
/// before, or not at all, and the pick after it stands.
#[test]
fn a_version_refused_never_undoes_the_pick_after_it() {
    let site = Site::open("0.5.8", false, true);
    site.release(&["0.5.8", "0.5.9"]);
    let here = HERE.get();
    config::update(|c| (c.pinned_version, c.pinned_from) = ("0.5.7".into(), "0.5.8".into()));
    *CHOICE.lock().unwrap() = None;
    let job = Job::asked();
    let kept = CHOICE.lock().unwrap();
    let refusing = std::thread::spawn(move || {
        HERE.set(here);
        get_chosen(&job, "0.5.7", true);
    });
    // It is at the choice, which is held here: has it kept others from asking?
    let begun = Instant::now();
    let mut held = 0;
    while held < 20 && begun.elapsed() < Duration::from_secs(5) {
        held = if FLIGHT.try_lock().is_err() { held + 1 } else { 0 };
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(kept);
    refusing.join().unwrap();
    assert_eq!(held, 20, "another could be picked, and undone");
    assert!(choice().pinned.is_empty() && back_failed().is_some());
    switch_to("0.5.9");
    assert_eq!((choice().pinned.as_str(), ready().as_str(), back_failed()), ("0.5.9", "0.5.9", None));
}

/// A server that never answers the door is given up on in seconds, however long what it
/// has may take to arrive.
#[test]
fn a_connection_that_hangs_is_given_up_on_soon() {
    let timeouts = agent("https://downloads.noobify.xyz/latest.json", DOWNLOAD_MOST).config().timeouts();
    assert_eq!((timeouts.connect, timeouts.global), (Some(Duration::from_secs(8)), Some(DOWNLOAD_MOST)));
}

/// What is said of a version chosen and of "Update automatically" beside it agree.
#[test]
fn updates_are_said_to_be_paused_while_a_version_stays() {
    let of = |pinned: &str, from: &str| paused_words(&Choice { pinned: pinned.into(), from: from.into(), ..Default::default() }, "0.5.8");
    for (pinned, from) in [("0.5.8", ""), ("0.5.7", "0.5.8")] {
        let said = of(pinned, from).unwrap();
        assert!(said.starts_with(&format!("Paused while you stay on {pinned}")) && said.contains("newer"), "{said}");
    }
    assert_eq!((of("", ""), of("0.5.7", "0.5.6")), (None, None));
    let site = Site::open("0.5.8", false, true);
    site.release(&["0.5.8", "0.5.9"]);
    site.poll();
    assert!(auto_paused().is_none() && state().words().contains("installs when you close"));
    switch_to("0.5.8");
    assert!(auto_paused().is_some());
}

/// One of the two manifests refused isn't "Up to date".
#[test]
fn an_unsigned_manifest_is_not_passed_over_in_silence() {
    let site = Site::open("0.5.9", true, true);
    site.release(&["0.5.9", "0.6.0-beta.6"]);
    site.put("/latest-experimental.json", serde_json::to_vec(&Manifest { signature: String::new(), ..site.manifest("0.6.0-beta.6") }).unwrap());
    site.poll();
    assert!(matches!(state(), State::Failed(why) if why.contains("isn't signed")));
    // And the other's news is still news.
    site.release(&["0.5.10"]);
    site.poll();
    assert_eq!(ready(), "0.5.10");
}

/// Of switches made one after another, each before the last has come through, only the
/// last is had, however late the others are.
#[test]
fn of_quick_switches_the_last_one_counts() {
    let site = Site::open("0.6.0-beta.5", true, true);
    site.release(&["0.5.7", "0.5.8", "0.5.9", "0.6.0-beta.6"]);
    let here = HERE.get();
    for (now, then) in [("0.6.0-beta.6", "0.5.7"), ("0.5.7", "0.5.8"), ("0.5.8", "0.5.9")] {
        site.halfway(now, move |_| {
            HERE.set(here);
            switch_to(then);
            // (Late: the rest of its bytes only now.)
            std::thread::sleep(Duration::from_millis(150));
        });
    }
    site.poll();
    let begun = Instant::now();
    while ready() != "0.5.9" && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!((ready().as_str(), config::load().pinned_version.as_str()), ("0.5.9", "0.5.9"));
    assert!(no_parts());
    // A job that is over changes nothing, and one by itself waits for one asked for.
    let old = Job::asked();
    let new = Job::asked();
    old.set(State::Current);
    assert!(old.over() && !new.over() && Job::idle().is_none());
    drop(old);
    assert!(Job::idle().is_none(), "the newer one is still at work");
    assert_eq!(ready(), "0.5.9");
    drop(new);
    assert!(Job::idle().is_some());
}

/// Asked again with its ETag, a manifest that hasn't changed isn't sent again; one that
/// has is.
#[test]
fn a_look_that_finds_nothing_new_gets_no_bytes() {
    let site = Site::open("0.5.9", false, true);
    site.release(&["0.5.9"]);
    let last = |site: &Site| site.shelf.lock().unwrap().asked.last().cloned().unwrap();
    site.poll();
    let (_, known, bytes) = last(&site);
    assert!(known.is_empty() && bytes > 0);
    for _ in 0..3 {
        site.poll();
        let (path, known, bytes) = last(&site);
        assert!(path == "/latest.json" && !known.is_empty() && bytes == 0);
        assert_eq!(state(), State::Current);
    }
    site.release(&["0.5.10"]);
    site.poll();
    assert_eq!(ready(), "0.5.10");
    let fetched = site.fetched("0.5.10");
    // Ready, it stays so through looks that find the same.
    site.poll();
    assert_eq!((ready().as_str(), site.fetched("0.5.10"), fetched), ("0.5.10", 1, 1));
    let (path, _, bytes) = last(&site);
    assert_eq!((path.as_str(), bytes), ("/latest.json", 0), "nor is the new one sent twice");
}

#[test]
fn a_look_is_due_every_twenty_minutes_and_at_once_on_waking() {
    let now = 1_000_000;
    let after = |ago: u64, fails: u32| Watch { last: Some(now - ago), fails };
    assert_eq!(POLL, 1200);
    assert!(Watch::default().due(now, None), "the first");
    assert!(!after(0, 0).due(now, None) && !after(POLL - 1, 0).due(now, None));
    assert!(after(POLL, 0).due(now, None) && after(9 * 3600, 0).due(now, None));
    // Focus asks, however often; the last look decides.
    for _ in 0..50 {
        focused();
        assert!(!after(60, 0).due(now, None));
    }
    assert!(std::mem::take(&mut *POKED.lock().unwrap()));
    // One that failed, sooner, but never sooner than a minute nor later than the rest.
    assert!(!after(59, 1).due(now, None) && after(60, 1).due(now, None));
    assert!(!after(119, 2).due(now, None) && after(120, 2).due(now, None));
    assert!(after(POLL, 40).due(now, None));
    // Something to try again, when it is time.
    assert!(!after(60, 0).due(now, Some(now + 1)) && after(60, 0).due(now, Some(now)));
    assert!(!after(59, 1).due(now, Some(0)), "nor over and over while nothing answers");
    // The clock set back.
    assert!(Watch { last: Some(now + 500), fails: 0 }.due(now, None));
    // The window tells of its focus.
    assert!(include_str!("views.rs").replace("\r\n", "\n").contains("Event::WindowFocused(true))) {\n            crate::update::focused();"));
}

/// What fails is tried again, a while later each time and never given up for good.
#[test]
fn a_failure_is_tried_again_and_never_locks_a_version_out() {
    let mut r = Retry::default();
    let mut now = 1_000_000;
    let mut waits = Vec::new();
    for _ in 0..8 {
        r = r.failed("0.5.9", now, true);
        assert!(r.waits("0.5.9", now) && !r.waits("0.5.10", now));
        waits.push(r.next - now);
        now = r.next;
        assert!(!r.waits("0.5.9", now));
    }
    assert_eq!(waits, [60, 120, 240, 480, 960, DAY, 60, 120]);
    assert_eq!(r.failed("0.5.10", now, true).fails, 1, "another version starts afresh");
    assert!(!r.waits("0.5.9", 5), "a clock set back");
    // A download that is refused twice comes through the third time.
    let site = Site::open("0.5.8", false, true);
    site.release(&["0.5.9"]);
    let setup = "/v0.5.9/Noobify-0.5.9-setup.exe";
    site.put(setup, b"not it".to_vec());
    for fails in 1..=2 {
        site.poll();
        assert!(matches!(state(), State::Failed(_)));
        assert_eq!(config::load().update_retry.fails, fails);
        // Not before its time.
        site.poll();
        assert_eq!(site.fetched("0.5.9"), fails as usize);
        assert!(!WATCH.lock().unwrap().due(crate::now_secs(), retry_at()));
        config::update(|c| c.update_retry.next = 0);
        assert!(WATCH.lock().unwrap().due(crate::now_secs(), retry_at()));
    }
    site.put(setup, setup_bytes("0.5.9"));
    site.poll();
    assert_eq!(ready(), "0.5.9");
    // Its setup didn't install it: said, then ready again without being asked.
    site.setup_ran();
    site.reopened("0.5.8");
    assert!(matches!(state(), State::NotInstalled(_)), "{:?}", state());
    config::update(|c| c.update_retry.next = 0);
    site.poll();
    assert_eq!(ready(), "0.5.9");
    // Or at once, when asked, or for a newer one.
    site.setup_ran();
    site.reopened("0.5.8");
    check_now();
    assert_eq!(ready(), "0.5.9");
    site.setup_ran();
    site.release(&["0.5.10"]);
    site.reopened("0.5.8");
    assert_eq!(ready(), "0.5.10");
}

/// A download nothing more arrives of is given up, not waited for.
#[test]
fn a_download_that_stalls_is_given_up() {
    let site = Site::open("0.5.8", false, true);
    site.release(&["0.5.9"]);
    site.halfway("0.5.9", |_| std::thread::sleep(Duration::from_secs(8)));
    let job = Job::asked();
    let m = verified(site.manifest("0.5.9")).unwrap();
    let begun = Instant::now();
    let why = pull(&job, &m, &installer("0.5.9").unwrap(), Duration::from_millis(700)).unwrap_err();
    assert!(why.contains("nothing more arrived") && begun.elapsed() < Duration::from_secs(6), "{why}");
    assert!(no_parts());
}

/// Automatic updates turned on look at once; off, they let go of what came by itself and
/// not of what was asked for.
#[test]
fn automatic_updates_act_as_soon_as_they_are_switched() {
    let site = Site::open("0.5.8", false, false);
    site.release(&["0.5.7", "0.5.9"]);
    site.poll();
    assert!(matches!(state(), State::Available(_)));
    set_auto(true);
    assert_eq!(ready(), "0.5.9");
    set_auto(false);
    assert!(matches!(state(), State::Available(_)));
    switch_to("0.5.7");
    set_auto(false);
    assert_eq!(ready(), "0.5.7");
}

/// In every case there is: a version chosen is never fetched over, an experimental one
/// never without asking for those, and nothing below the floor, ever.
#[test]
fn what_a_version_means_holds_in_every_case() {
    let versions = ["0.4.9", "0.5.0", "0.5.8", "0.5.9", "0.6.0-beta.5", "0.6.0-beta.6", "0.6.0"];
    let mut got = 0;
    for current in versions {
        for found in versions {
            for bits in 0..256u32 {
                let on = |n: u32| bits & (1 << n) != 0;
                let choice = if on(0) { Choice { pinned: current.into(), ..Default::default() } } else { Choice::default() };
                let retry = if on(1) { Retry::default().failed(found, 100, on(2)) } else { Retry::default() };
                let here = Here { current, choice, early: on(3), auto: on(4), why: if on(5) { Why::Switch } else { Why::Poll }, installed: on(6), smart_app_control: on(7), blocked: String::new(), retry, now: 100 };
                let step = decide(&Manifest { version: found.into(), ..Default::default() }, &here);
                let case = format!("{current} finds {found}, {bits:08b}: {step:?}");
                if found == current || (experimental(found) && !on(3)) || (!newer(found, current) && (on(3) || !experimental(current))) {
                    assert_eq!(step, Step::Current, "{case}");
                }
                if step == Step::Get {
                    got += 1;
                    assert!(!on(0) && !on(1) && on(6) && !on(7) && !newer(FLOOR, found), "{case}");
                    assert!(on(4) || (experimental(current) && !on(3)) || (on(5) && experimental(found)), "{case}");
                }
                if on(0) {
                    assert!(matches!(step, Step::Hold | Step::Current), "{case}");
                }
            }
        }
    }
    assert!(got > 50, "{got}");
}

/// Closed, noobify installs what is ready and stays closed; restarted for it, it comes
/// back. By what setup is told, and by what installer.iss does with that.
#[test]
fn closing_installs_and_opens_nothing_restarting_comes_back() {
    let m = || State::Ready(Manifest { version: "0.5.9".into(), ..Default::default() });
    assert_eq!(leave(false, &m(), false), Leave::Quietly);
    assert_eq!(leave(true, &m(), false), Leave::AndBack);
    // Not as the computer shuts down, nor with nothing ready.
    assert_eq!(leave(false, &m(), true), Leave::Nothing);
    for no in [State::Off, State::Current, State::Held(Manifest::default()), State::Available(Manifest::default()), State::Downloading(Manifest::default(), 99), State::Failed(String::new())] {
        assert_eq!(leave(false, &no, false), Leave::Nothing, "{no:?}");
    }
    let log = Path::new("setup.log");
    let quietly = setup_args(None, log);
    assert_eq!(quietly, ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/FORCECLOSEAPPLICATIONS", "/LOG=setup.log"]);
    let back = setup_args(Some(&["--a".to_owned(), "b".to_owned()]), log);
    assert_eq!(back, ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/FORCECLOSEAPPLICATIONS", "/RELAUNCH", "/RELAUNCHARGS=--a b", "/LOG=setup.log"]);
    let iss = include_str!("../installer.iss").replace("\r\n", "\n");
    let run = iss.split("\n[Run]\n").nth(1).unwrap().split("\n[").next().unwrap();
    let opens: Vec<&str> = run.lines().filter(|l| l.starts_with("Filename:")).collect();
    assert_eq!(opens.len(), 2);
    for entry in opens {
        assert!(entry.contains("skipifsilent") || entry.ends_with("Check: Relaunch"), "{entry}");
    }
    assert!(iss.contains("CompareText(ParamStr(I), '/RELAUNCH') = 0"));
    assert!(iss.contains("RestartApplications=no") && iss.contains("if Installed or not Relaunch() then\n    Exit;"));
}

#[test]
fn what_is_ready_is_checked_again_before_it_is_run() {
    let site = Site::open("0.5.8", false, true);
    site.release(&["0.5.9"]);
    site.poll();
    let State::Ready(m) = state() else { panic!() };
    assert_eq!(hold(&m).unwrap().manifest.version, "0.5.9");
    std::fs::write(installer("0.5.9").unwrap(), "other").unwrap();
    assert!(hold(&m).is_err() && !installer("0.5.9").unwrap().exists());
}

#[test]
fn a_banner_is_for_what_can_be_acted_on() {
    let m = |v: &str| Manifest { version: v.into(), notes: "Faster search.\nMore.".into(), ..Default::default() };
    let none = Choice::default();
    let show = |state: State, c: &Choice, later: &str, installed: bool| banner_for(&state, later, c, installed, "0.5.8").map(|b| (b.version, b.act));
    let is = |v: &str, act: Act| Some((v.to_owned(), act));
    assert_eq!(banner_for(&State::Ready(m("0.5.9")), "", &none, true, "0.5.8").unwrap().summary, "Faster search.");
    assert_eq!(show(State::Ready(m("0.5.9")), &none, "", true), is("0.5.9", Act::Restart));
    assert_eq!(show(State::Available(m("0.5.9")), &none, "", true), is("0.5.9", Act::Download));
    assert_eq!(show(State::Available(m("0.5.9")), &none, "", false), is("0.5.9", Act::Page));
    assert_eq!(show(State::Ready(m("0.5.7")), &none, "", true), is("0.5.7", Act::Switch));
    let chosen = Choice { pinned: "0.5.9".into(), from: "0.5.8".into(), ..Default::default() };
    assert_eq!(show(State::Ready(m("0.5.9")), &chosen, "", true), is("0.5.9", Act::Switch));
    // Put away: for that version only.
    assert_eq!(show(State::Ready(m("0.5.9")), &none, "0.5.9", true), None);
    assert_eq!(show(State::Ready(m("0.5.10")), &none, "0.5.9", true), is("0.5.10", Act::Restart));
    // "Dismiss": that one and any before it.
    let stays = |dismissed: &str| Choice { pinned: "0.5.8".into(), dismissed: dismissed.into(), ..Default::default() };
    assert_eq!(show(State::Held(m("0.6.0-beta.6")), &stays(""), "", true), is("0.6.0-beta.6", Act::Newer));
    assert_eq!(show(State::Held(m("0.6.0-beta.6")), &stays("0.6.0-beta.6"), "", true), None);
    assert_eq!(show(State::Held(m("0.5.10")), &stays("0.6.0-beta.6"), "", true), None);
    assert_eq!(show(State::Held(m("0.6.0-beta.7")), &stays("0.6.0-beta.6"), "", true), is("0.6.0-beta.7", Act::Newer));
    // (One that is no version, from settings edited or damaged, mutes nothing; and goes.)
    for broken in ["garbage", "0.6.0-beta", " ", "99999999999999999999.0.0"] {
        assert_eq!(show(State::Held(m("0.5.9")), &stays(broken), "", true), is("0.5.9", Act::Newer), "{broken}");
        let mut c = config::Config { pinned_version: "0.5.8".into(), dismissed_version: broken.into(), ..Default::default() };
        settle(&mut c, "0.5.8");
        assert_eq!((c.dismissed_version.as_str(), c.pinned_version.as_str()), ("", "0.5.8"));
    }
    for state in [State::Off, State::Unchecked, State::Checking, State::Current, State::Downloading(m("0.5.9"), 5), State::Blocked(m("0.5.9")), State::NotInstalled(m("0.5.9")), State::Failed("x".into()), State::Ready(m("0.5.8")), State::Available(m("0.5.7"))] {
        assert_eq!(show(state.clone(), &none, "", true), None, "{state:?}");
    }
}

/// A version gone back to with an older noobify, which wrote it down by its old name,
/// stays; and none of this is read into settings from before there was any.
#[test]
fn a_choice_made_in_an_older_noobify_is_kept() {
    let mut old: config::Config = serde_json::from_str(r#"{"update_auto": true, "update_tried": "0.5.7", "update_checked": 5, "update_hold": "0.5.9"}"#).unwrap();
    settle(&mut old, "0.5.9");
    assert!(settled(&choice_of(&old), "0.5.9") && old.update_hold == "0.5.9");
    // Updated since, by hand: over.
    settle(&mut old, "0.5.10");
    assert!(choice_of(&old) == Choice::default() && old.update_hold.is_empty());
    let mut none: config::Config = serde_json::from_str("{}").unwrap();
    settle(&mut none, "0.5.9");
    assert_eq!((choice_of(&none), none.update_retry), (Choice::default(), Retry::default()));
}
