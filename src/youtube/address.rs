//! Where a song's sound is on YouTube, asked for before the song is played (see
//! `playfirst`): yt-dlp takes a second or three to work that out, and little else of a
//! song's start takes any time. Kept in memory only, until shortly before YouTube lets
//! it lapse. A song played with one known is read from there at once, piece by piece;
//! without one, or when what it leads to won't answer, yt-dlp fetches it as ever.

use super::*;
use std::collections::VecDeque;
use std::sync::Condvar;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Address {
    /// The video it is the sound of.
    upload: String,
    url: String,
    /// How many bytes there are, 0 where not said.
    size: u64,
    /// What yt-dlp would send along.
    headers: Vec<(String, String)>,
    /// Good until then (unix seconds).
    until: u64,
    /// Of another version than the song's own, got ready in case it is picked (see
    /// `picker`): never played unless it is.
    other: bool,
    /// Worked out the quick way (see `quick`): no good once that is being turned away.
    quick: bool,
}

/// Known addresses by their song's key in the bank, the newest last.
static KNOWN: Mutex<VecDeque<(String, Address)>> = Mutex::new(VecDeque::new());
/// An address being asked for.
struct Going {
    key: String,
    /// Of which upload, once that is known.
    upload: Option<String>,
    /// See `Address::other`.
    other: bool,
    /// Its song is now being played (so it is waited for, never dropped).
    claimed: Arc<AtomicBool>,
}

impl Going {
    /// Whether it is what the song with this key would be played from now.
    fn serves(&self, key: &str) -> bool {
        self.key == key
            && match chosen(key) {
                Some(id) => self.upload.as_ref().is_none_or(|u| *u == id),
                None => !self.other,
            }
    }
}

/// The addresses being asked for: one at a time for what `playfirst` gets ready, and
/// beside it the versions of a song the listener is choosing from.
static GOING: Mutex<Vec<Going>> = Mutex::new(Vec::new());
static FREED: Condvar = Condvar::new();

/// The longest yt-dlp is waited for.
const LONGEST: Duration = Duration::from_secs(15);
/// And the thorough way, which takes three times as long.
const LONGEST_THOROUGH: Duration = Duration::from_secs(25);
/// Asked for at once: a piece a slow line brings within its time, big enough that a
/// quick one isn't held up by asking.
const PIECE: u64 = 1024 * 1024;
/// How many times in a row nothing came before it is given up on.
const TRIES: u32 = 3;
/// What yt-dlp prints of a song: one line.
pub(super) const PRINT: &str = "%(.{id,url,protocol,filesize,http_headers})j";

/// An address out of what yt-dlp printed; none for sound that comes in pieces of its
/// own (a playlist of them), which only yt-dlp can put together.
fn read(line: &str, now: u64) -> Option<Address> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let url = v["url"].as_str().filter(|u| u.starts_with("http"))?.to_owned();
    if !matches!(v["protocol"].as_str(), Some("https" | "http")) {
        return None;
    }
    let lapses = url.split(['?', '&', '/']).find_map(|part| part.strip_prefix("expire=")).and_then(|t| t.parse::<u64>().ok());
    let headers = v["http_headers"].as_object().map(|h| h.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect()).unwrap_or_default();
    Some(Address { upload: v["id"].as_str()?.to_owned(), url, size: v["filesize"].as_u64().unwrap_or(0), headers, until: lapses.map_or(now + 3600, |t| t.saturating_sub(600)), other: false, quick: false })
}

/// The address known for this song, if it is still good and still of the upload it
/// plays (another may have been chosen by hand since).
fn known(source: &Source) -> Option<Address> {
    let (key, now) = (key_of(source), crate::now_secs());
    let mut all = KNOWN.lock().unwrap();
    all.retain(|(_, a)| a.until > now && !(a.quick && quick::off()));
    let picked = chosen(&key);
    all.iter().find(|(k, a)| *k == key && picked.as_ref().map_or(!a.other, |id| *id == a.upload)).map(|(_, a)| a.clone())
}

/// Whether the address of this upload is known for the song with this key.
pub(super) fn known_of(key: &str, upload: &str) -> bool {
    let now = crate::now_secs();
    KNOWN.lock().unwrap().iter().any(|(k, a)| k == key && a.upload == upload && a.until > now && !(a.quick && quick::off()))
}

fn keep(key: String, address: Address) {
    let mut all = KNOWN.lock().unwrap();
    // (In place of the same upload's, or of the song's own from before.)
    all.retain(|(k, a)| *k != key || a.upload != address.upload && (a.other || address.other));
    all.push_back((key, address));
    while all.len() > 100 {
        all.pop_front();
    }
}

#[cfg(test)]
pub(super) fn keep_url(source: &Source, id: &str, url: &str, size: u64) {
    keep(key_of(source), Address { upload: id.into(), url: url.into(), size, headers: Vec::new(), until: u64::MAX, other: false, quick: false });
}

/// None of those known is good any more: YouTube is asked from elsewhere from here on
/// (over IPv4 only, see `health`).
pub(super) fn forget_all() {
    KNOWN.lock().unwrap().clear();
}

fn forget(key: &str, upload: &str) {
    KNOWN.lock().unwrap().retain(|(k, a)| k != key || a.upload != upload);
}

/// Whether nothing is left to get ready for this song: its sound is here or coming, or
/// where it is is known.
pub(crate) fn ready(source: &Source) -> bool {
    let key = key_of(source);
    in_bank(source) || ACTIVE.lock().unwrap().iter().any(|(k, _)| *k == key) || known(source).is_some()
}

/// The song with this key is being played: an address being asked for it is waited for
/// rather than dropped for it.
pub(super) fn claim(key: &str) {
    for going in GOING.lock().unwrap().iter().filter(|g| g.serves(key)) {
        going.claimed.store(true, Ordering::Relaxed);
    }
}

/// Works out which upload this song plays and where its sound is, as long as it is
/// `wanted` and no other song is getting ready to be heard. Whether that came to an
/// end, good or bad (false: dropped partway).
pub(crate) fn prepare(source: &Source, wanted: &dyn Fn() -> bool) -> bool {
    prepare_as(source, None, wanted)
}

/// `prepare`, for the upload `id` of this song, one the listener may pick for it.
pub(super) fn prepare_version(source: &Source, id: &str, wanted: &dyn Fn() -> bool) -> bool {
    prepare_as(source, Some(id), wanted)
}

fn prepare_as(source: &Source, version: Option<&str>, wanted: &dyn Fn() -> bool) -> bool {
    struct Over(Arc<AtomicBool>);
    impl Drop for Over {
        fn drop(&mut self) {
            GOING.lock().unwrap().retain(|g| !Arc::ptr_eq(&g.claimed, &self.0));
            FREED.notify_all();
        }
    }
    let Ok(pass) = crate::limits::YOUTUBE_MEDIA.gate() else { return false };
    let key = key_of(source);
    let claimed = Arc::new(AtomicBool::new(false));
    GOING.lock().unwrap().push(Going { key: key.clone(), upload: version.map(str::to_owned), other: version.is_some(), claimed: claimed.clone() });
    let _over = Over(claimed.clone());
    let dropped = || !claimed.load(Ordering::Relaxed) && (!wanted() || crate::jobs::foreground_loading());
    let upload = match source {
        _ if version.is_some() => version.map(str::to_owned),
        Source::File(_) => return true,
        _ if chosen(&key).is_some() => chosen(&key),
        Source::Video(id, _) => Some(id.clone()),
        Source::Match(query, secs, key, mark) => ranked(query, *secs, *mark, key, false).into_iter().find(|id| !gone_now(id)),
    };
    // (SoundCloud's comes in pieces: nothing to know ahead.)
    let Some(upload) = upload.filter(|id| !is_sound(id) && !gone_now(id)) else { return true };
    if let Some(going) = GOING.lock().unwrap().iter_mut().find(|g| Arc::ptr_eq(&g.claimed, &claimed)) {
        going.upload = Some(upload.clone());
    }
    if dropped() {
        return false;
    }
    match ask(&upload, &pass, &dropped) {
        Asked::Got(address) => {
            crate::trace(&format!("address: {upload} is ready"));
            keep(key, Address { other: version.is_some(), ..address });
            true
        }
        Asked::Nothing => true,
        Asked::Dropped => {
            crate::trace(&format!("address: {upload} let go of"));
            false
        }
    }
}

enum Asked {
    Got(Address),
    Nothing,
    Dropped,
}

/// In tests, what is run in place of yt-dlp, by the video asked for.
#[cfg(test)]
pub(super) static FAKE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn ask(upload: &str, pass: &crate::limits::Pass, dropped: &dyn Fn() -> bool) -> Asked {
    asked("page");
    let mut cmd = yt_dlp(pass);
    let quick = !quick::off();
    crate::limits::flight::quick(quick);
    let longest = if quick { LONGEST } else { LONGEST_THOROUGH };
    #[cfg(test)]
    if let Some((_, fake)) = FAKE.lock().unwrap().iter().find(|(id, _)| id == upload) {
        cmd = crate::procs::quiet_cmd(fake);
        cmd.env("NOOBIFY_WAY", if quick { "quick" } else { "thorough" });
    }
    if !cfg!(test) {
        if quick {
            cmd.arg("--no-js-runtimes");
        }
        cmd.args(["-f", AUDIO_FORMAT, "--no-playlist", "--no-warnings", "--quiet", "--print", PRINT, "--", &watch_url(upload)]);
    }
    let Ok(mut child) = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return Asked::Nothing };
    let began = Instant::now();
    // (What it prints is a few KB, which a pipe holds: read once it has gone.)
    let ended = loop {
        match child.try_wait() {
            Ok(None) if dropped() || began.elapsed() > longest => {
                crate::procs::kill(&mut child);
                let _ = child.wait();
                return if began.elapsed() > longest { Asked::Nothing } else { Asked::Dropped };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Ok(Some(status)) => break status.success(),
            Err(_) => break false,
        }
    };
    let out = child.stdout.take().map(|mut pipe| crate::procs::read_most(&mut pipe, crate::procs::MOST_SAID)).unwrap_or_default();
    if !ended {
        let said = child.stderr.take().map(|mut pipe| crate::procs::read_most(&mut pipe, 1 << 20)).unwrap_or_default();
        // (A refusal closes YouTube's gate, as one heard while playing does.)
        let said = String::from_utf8_lossy(&said);
        if let Some(error) = error_lines(&said).last() {
            if gone_for_good(error) {
                mark_gone(upload);
            }
            saw_error(pass, upload, error);
        }
        crate::limits::flight::came(crate::limits::flight::Outcome::Failed);
        return Asked::Nothing;
    }
    crate::limits::flight::came(crate::limits::flight::Outcome::Came);
    String::from_utf8_lossy(&out).lines().find_map(|line| read(line, crate::now_secs())).map_or(Asked::Nothing, |a| Asked::Got(Address { quick, ..a }))
}

/// The address to play this song from: the one known, or the one being asked for right
/// now, waited for while `still`.
fn for_playing(source: &Source, still: &dyn Fn() -> bool) -> Option<Address> {
    let key = key_of(source);
    claim(&key);
    let mut going = GOING.lock().unwrap();
    while still() && going.iter().any(|g| g.serves(&key)) {
        going = FREED.wait_timeout(going, Duration::from_millis(100)).unwrap().0;
    }
    drop(going);
    known(source)
}

/// Fetches a song's sound into `file` from its known address. None, the file as it
/// was, when there is none or nothing came of it; a song that broke off partway and
/// couldn't be gone on with is left as such (`Cache::whole`).
pub(super) fn fetch(cache: &Cache, source: &Source, file: &mut impl std::io::Write) -> Option<&'static crate::limits::Limiter> {
    let key = key_of(source);
    // (Into the song's own place, or beside it for a version picked by hand: any other
    // copy made beside it notes its own upload.)
    let beside = cache.path.extension().is_some_and(|x| x == "swap") && chosen(&key).is_some();
    if !beside && cache.path.extension().is_none_or(|x| x != "audio") || !from_youtube(source) {
        return None;
    }
    let mut address = for_playing(source, &|| !cache.cancel.load(Ordering::Relaxed))?;
    let pass = crate::limits::YOUTUBE_MEDIA.gate().ok()?;
    crate::trace("audio: reading it from its known address");
    forget(&key, &address.upload);
    // (Noted once something of it is really here: see `piece`.)
    let note = (matches!(source, Source::Match(..)) && chosen(&key).is_none()).then(|| bank().join(&key).with_extension("id"));
    cache.asked.lock().unwrap().push(address.upload.clone());
    // (YouTube's addresses are good only from where they were asked for: see `health`.)
    let family = if health::ipv4_only() { ureq::config::IpFamily::Ipv4Only } else { ureq::config::IpFamily::Any };
    let agent = crate::http::agent_with(ureq::Agent::config_builder().ip_family(family).http_status_as_error(false).timeout_connect(Some(Duration::from_secs(5))).timeout_recv_response(Some(Duration::from_secs(8))).timeout_global(Some(Duration::from_secs(25))));
    let (mut at, mut failed, mut renewed) = (0u64, 0, false);
    while address.size == 0 || at < address.size {
        let came = piece(cache, &agent, &mut address, at, file, note.as_deref());
        at += came.bytes;
        // (A fresh one forbidden at its first byte: so would the next be. See `quick`.)
        if came.forbidden && at == 0 && address.quick {
            quick::turned_away();
            cache.quick_refused.store(true, Ordering::Relaxed);
        }
        if cache.cancel.load(Ordering::Relaxed) || cache.disk.load(Ordering::Relaxed) || came.over {
            break;
        }
        failed = if came.bytes > 0 { 0 } else { failed + 1 };
        if came.lapsed || failed >= TRIES {
            // Nothing at all: yt-dlp's turn, as if none had been known. Partway, a new
            // address of the very same file carries on where this one stopped.
            let again = (at > 0 && !renewed && crate::net::up()).then(|| ask(&address.upload, &pass, &|| cache.cancel.load(Ordering::Relaxed)));
            match again {
                Some(Asked::Got(new)) if new.size == address.size && address.size > 0 => (address, renewed, failed) = (new, true, 0),
                _ => break,
            }
        } else if failed > 0 {
            std::thread::sleep(Duration::from_millis(250 * u64::from(failed)));
        }
    }
    if at == 0 {
        crate::trace("audio: its known address gave nothing");
        return None;
    }
    if !crate::net::up() && at < address.size {
        cache.offline.store(true, Ordering::Relaxed);
    }
    cache.whole.store(at == address.size && !cache.cancel.load(Ordering::Relaxed) && !cache.disk.load(Ordering::Relaxed), Ordering::Relaxed);
    if address.quick && cache.whole.load(Ordering::Relaxed) {
        quick::succeeded();
    }
    Some(&crate::limits::YOUTUBE_MEDIA)
}

/// What one request for a piece came to.
#[derive(Default)]
struct Came {
    bytes: u64,
    /// The address is no good any more.
    lapsed: bool,
    /// It was turned away as forbidden.
    forbidden: bool,
    /// There is nothing further (a size never said, and the end reached).
    over: bool,
}

/// The piece a `Content-Range` says is sent: its first and last byte, and the size of
/// the whole ("bytes 0-1048575/3433514").
fn range_of(said: &str) -> Option<(u64, u64, u64)> {
    let (range, size) = said.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (from, to) = range.split_once('-')?;
    Some((from.trim().parse().ok()?, to.trim().parse().ok()?, size.trim().parse().ok()?))
}

/// Reads the piece from `at` on into `file`; with the song's first bytes, `note` gets
/// the upload they are of.
fn piece(cache: &Cache, agent: &ureq::Agent, address: &mut Address, at: u64, file: &mut impl std::io::Write, note: Option<&std::path::Path>) -> Came {
    let mut came = Came::default();
    let mut request = agent.get(&address.url);
    for (name, value) in address.headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("accept-encoding") && !k.eq_ignore_ascii_case("range")) {
        request = request.header(name, value);
    }
    let Ok(mut answer) = request.header("Accept-Encoding", "identity").header("Range", format!("bytes={at}-{}", at + PIECE - 1)).call() else { return came };
    let mut left = match answer.status().as_u16() {
        206 => match answer.headers().get("content-range").and_then(|r| r.to_str().ok()).and_then(range_of) {
            // (Just what was asked for, or less of it: anything else, written where the
            // file is at, would make a file that looks whole and isn't the song.)
            Some((from, to, size)) if from == at && to >= at && to < (at + PIECE).min(size) && (address.size == 0 || address.size == size) => {
                address.size = size;
                to - from + 1
            }
            // (Another file than the one begun, or no telling.)
            _ => return Came { lapsed: true, ..came },
        },
        429 | 500..=599 => return came,
        status => return Came { lapsed: true, forbidden: status == 403, ..came },
    };
    let mut body = answer.body_mut().as_reader();
    let mut chunk = [0u8; 32 * 1024];
    while left > 0 && !cache.cancel.load(Ordering::Relaxed) {
        give_way(cache, &AtomicBool::new(false));
        let most = chunk.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let Ok(n) = body.read(&mut chunk[..most]) else { break };
        if n == 0 {
            break;
        }
        if disk_refuses(&cache.path) || file.write_all(&chunk[..n]).is_err() {
            wont_write(cache);
            break;
        }
        let _ = file.flush();
        came.bytes += n as u64;
        left -= n as u64;
        if let Some(note) = note.filter(|_| at + came.bytes == n as u64) {
            let _ = crate::config::save(note, &address.upload);
        }
        if cache.bytes.fetch_add(n as u64, Ordering::Relaxed) == 0 {
            crate::trace("audio: first bytes arrived");
        }
    }
    came.over = address.size > 0 && at + came.bytes >= address.size;
    came
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// One connection's answer to a request for the bytes from `at`: the status, and how
    /// many of them are sent before it hangs up (all asked for, `None`).
    type Answers = fn(request: usize, at: usize) -> (u16, Option<usize>);

    /// A server on this PC sending `sound` by ranges, `rate` bytes a second (0: at
    /// once), as `answers` says. Its address, and every range asked for.
    pub(crate) fn serve(sound: Arc<Vec<u8>>, rate: usize, answers: Answers) -> (String, Arc<Mutex<Vec<usize>>>) {
        serve_saying(sound, rate, answers, |from, to| (from, to))
    }

    /// `serve`, sending (and saying it sends) what `says` makes of the bytes asked for.
    fn serve_saying(sound: Arc<Vec<u8>>, rate: usize, answers: Answers, says: fn(usize, usize) -> (usize, usize)) -> (String, Arc<Mutex<Vec<usize>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/sound?expire=4000000000", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (sound, log) = (sound.clone(), log.clone());
                std::thread::spawn(move || {
                    let (mut head, mut byte) = (Vec::new(), [0u8; 1]);
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).to_lowercase();
                    let range = head.split("range: bytes=").nth(1).and_then(|r| r.split("\r\n").next()).expect("asked by range").to_owned();
                    let (from, to) = range.split_once('-').unwrap();
                    let (from, to) = (from.parse::<usize>().unwrap(), to.parse::<usize>().unwrap().min(sound.len() - 1));
                    let nth = {
                        let mut log = log.lock().unwrap();
                        log.push(from);
                        log.len()
                    };
                    let (status, most) = answers(nth, from);
                    if status != 206 {
                        let _ = write!(stream, "HTTP/1.1 {status} No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    }
                    let (from, to) = says(from, to);
                    let to = to.min(sound.len() - 1);
                    let _ = write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sound.len(), to - from + 1);
                    let body = &sound[from..=to];
                    for part in body[..most.unwrap_or(body.len()).min(body.len())].chunks(4096) {
                        if stream.write_all(part).is_err() {
                            return;
                        }
                        if rate > 0 {
                            std::thread::sleep(Duration::from_secs_f64(part.len() as f64 / rate as f64));
                        }
                    }
                });
            }
        });
        (address, asked)
    }

    fn sound(len: usize) -> Arc<Vec<u8>> {
        Arc::new((0..len).map(|i| (i * 31 % 251) as u8).collect())
    }

    /// A song only this test plays, its audio's place in the bank, and a download of it.
    fn song(id: &str) -> (Source, Cache) {
        crate::store::test_profile();
        let _ = std::fs::create_dir_all(bank());
        let source = Source::Video(id.into(), None);
        let path = bank().join(key_of(&source)).with_extension("audio");
        (source, Cache { path, ..Default::default() })
    }

    fn at(id: &str, url: &str, size: u64) -> Address {
        Address { upload: id.into(), url: url.into(), size, headers: Vec::new(), until: u64::MAX, other: false, quick: false }
    }

    /// What `fetch` made of it, and the file it wrote.
    fn fetched(source: &Source, cache: &Cache) -> (bool, Vec<u8>) {
        let mut file = std::fs::File::create(&cache.path).unwrap();
        let came = fetch(cache, source, &mut file).is_some();
        let here = std::fs::read(&cache.path).unwrap();
        let _ = std::fs::remove_file(&cache.path);
        (came, here)
    }

    #[test]
    fn an_address_is_read_from_what_yt_dlp_prints() {
        let line = r#"{"id": "abcdefghijk", "url": "https://r1.example/videoplayback?expire=2000&ip=0", "protocol": "https", "filesize": 3433514, "http_headers": {"User-Agent": "x"}}"#;
        let got = read(line, 1_000).unwrap();
        assert_eq!((got.upload.as_str(), got.size, got.until), ("abcdefghijk", 3_433_514, 1_400), "good until ten minutes before it lapses");
        assert_eq!(got.headers, [("User-Agent".to_owned(), "x".to_owned())]);
        assert_eq!(read(&line.replace("filesize\": 3433514", "filesize\": null"), 1_000).unwrap().size, 0);
        // (Sound in pieces of its own is yt-dlp's to put together.)
        assert!(read(&line.replace("\"https\"", "\"m3u8_native\""), 1_000).is_none());
        assert!(read("", 1_000).is_none() && read("null", 1_000).is_none());
    }

    /// Read from a known address, piece after piece: the whole song, byte for byte, in
    /// place of a yt-dlp; also when a connection breaks off partway again and again.
    #[test]
    fn a_song_comes_whole_from_its_address_and_goes_on_where_it_broke_off() {
        let _turn = crate::limits::tests::lock();
        let all = sound(PIECE as usize * 2 + 12_345);
        for (id, answers) in [("addrWhole01", (|_, _| (206, None)) as Answers), ("addrBreaks1", |nth, _| (206, (nth % 2 == 1).then_some(300_000)))] {
            let (url, asked) = serve(all.clone(), 0, answers);
            let (source, cache) = song(id);
            keep(key_of(&source), at(id, &url, all.len() as u64));
            let (came, here) = fetched(&source, &cache);
            assert!(came && cache.whole.load(Ordering::Relaxed), "{id}");
            assert!(here == *all, "{id}: another file than was sent");
            assert_eq!(cache.bytes.load(Ordering::Relaxed), all.len() as u64);
            let asked = asked.lock().unwrap();
            assert!(asked.windows(2).all(|w| w[0] < w[1]), "{id}: asked again for what was here: {asked:?}");
        }
    }

    /// An address that lapsed gives nothing, and the song is fetched the usual way, its
    /// file untouched; lapsed partway, a new one of the same file carries on.
    #[test]
    fn a_lapsed_address_is_yt_dlps_turn_or_is_renewed_partway() {
        let _turn = crate::limits::tests::lock();
        let all = sound(PIECE as usize + 500_000);
        let (gone, _) = serve(all.clone(), 0, |_, _| (403, None));
        let (source, cache) = song("addrLapsed1");
        keep(key_of(&source), at("addrLapsed1", &gone, all.len() as u64));
        assert_eq!(fetched(&source, &cache), (false, Vec::new()));
        assert!(!cache.whole.load(Ordering::Relaxed) && known(&source).is_none(), "kept though it lapsed");

        let (lapses, _) = serve(all.clone(), 0, |_, at| if at == 0 { (206, None) } else { (403, None) });
        let (good, asked) = serve(all.clone(), 0, |_, _| (206, None));
        let (source, cache) = song("addrRenewed");
        keep(key_of(&source), at("addrRenewed", &lapses, all.len() as u64));
        let file = std::env::temp_dir().join(format!("noobify-address-{}.json", std::process::id()));
        std::fs::write(&file, serde_json::json!({ "id": "addrRenewed", "url": good, "protocol": "https", "filesize": all.len() }).to_string()).unwrap();
        FAKE.lock().unwrap().push(("addrRenewed".into(), format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, file.display())));
        let (came, here) = fetched(&source, &cache);
        let _ = std::fs::remove_file(&file);
        assert!(came && cache.whole.load(Ordering::Relaxed) && here == *all);
        assert_eq!(*asked.lock().unwrap(), [PIECE as usize], "carried on where the first stopped");
    }

    /// An answer that isn't the piece asked for (it starts elsewhere, or is more than
    /// that) is no answer: none of it is written, and the song never counts as whole.
    /// With nothing of it here, its upload isn't noted either (`.id`).
    #[test]
    fn a_piece_other_than_the_one_asked_for_is_never_taken() {
        let _turn = crate::limits::tests::lock();
        let all = sound(PIECE as usize * 2 + 12_345);
        type Says = fn(usize, usize) -> (usize, usize);
        for (n, (what, says, came)) in [
            ("from the start again", (|from, to| (0, to - from)) as Says, PIECE as usize),
            ("later than asked", |from, to| (from + 100, to), 0),
            ("more than asked", |from, to| (from, to + 100), 0),
            ("later than asked, partway", |from, to| (from + if from > 0 { 100 } else { 0 }, to), PIECE as usize),
        ].into_iter().enumerate() {
            let (url, _) = serve_saying(all.clone(), 0, |_, _| (206, None), says);
            let upload = format!("addrPiece0{n}");
            let (key, query) = (format!("sp-addrpiece0{n}"), format!("Artist - Piece {n}"));
            let source = Source::Match(query, 200, key.clone(), Mark::Unknown);
            let _ = std::fs::create_dir_all(bank());
            let cache = Cache { path: bank().join(&key).with_extension("audio"), ..Default::default() };
            let id = cache.path.with_extension("id");
            let _ = std::fs::remove_file(&id);
            FAKE.lock().unwrap().push((upload.clone(), "echo null".into()));
            keep(key, at(&upload, &url, all.len() as u64));
            let (_, here) = fetched(&source, &cache);
            assert!(!cache.whole.load(Ordering::Relaxed), "{what}: taken for the whole song");
            assert!(here == all[..came], "{what}: {} bytes here", here.len());
            assert_eq!(std::fs::read_to_string(&id).ok(), (came > 0).then_some(upload), "{what}");
            let _ = std::fs::remove_file(&id);
        }
        assert_eq!(range_of("bytes 5-9/10"), Some((5, 9, 10)));
        assert!(["bytes 5-9/*", "5-9/10", "bytes */10", ""].iter().all(|r| range_of(r).is_none()));
    }

    /// No longer wanted, the yt-dlp working an address out is stopped; the same song
    /// clicked, it is waited for instead, and plays from it.
    #[test]
    fn an_address_no_longer_wanted_is_dropped_and_one_clicked_is_waited_for() {
        let _turn = crate::limits::tests::lock();
        let _song = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        FAKE.lock().unwrap().push(("addrHangs01".into(), slowly(&["wait 30"])));
        let (source, _) = song("addrHangs01");
        let began = Instant::now();
        assert!(!prepare(&source, &|| began.elapsed() < Duration::from_millis(300)));
        assert!(began.elapsed() < Duration::from_secs(15), "waited for though not wanted");

        // Another song clicked: dropped for it too.
        let clicked = crate::jobs::song_waited();
        let began = Instant::now();
        assert!(!prepare(&source, &|| true));
        assert!(began.elapsed() < Duration::from_secs(15), "went on beside a song clicked");
        drop(clicked);

        // This very song clicked while it is worked out.
        let all = sound(200_000);
        let (url, _) = serve(all.clone(), 0, |_, _| (206, None));
        let file = std::env::temp_dir().join(format!("noobify-address-c-{}.json", std::process::id()));
        std::fs::write(&file, serde_json::json!({ "id": "addrClicked", "url": url, "protocol": "https", "filesize": all.len() }).to_string()).unwrap();
        FAKE.lock().unwrap().push(("addrClicked".into(), slowly(&["wait 1", &format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, file.display())])));
        let (source, cache) = song("addrClicked");
        let working = {
            let source = source.clone();
            std::thread::spawn(move || prepare(&source, &|| true))
        };
        while !GOING.lock().unwrap().iter().any(|g| g.key == key_of(&source)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        claim(&key_of(&source));
        let clicked = crate::jobs::song_waited();
        let (came, here) = fetched(&source, &cache);
        drop(clicked);
        assert!(working.join().unwrap(), "dropped for the very song it was for");
        assert!(came && here == *all);
        let _ = std::fs::remove_file(&file);
    }

    /// Another version chosen by hand since: the address of the one before isn't used.
    #[test]
    fn an_address_of_another_version_is_not_used() {
        let (source, _) = song("addrPicked1");
        let key = key_of(&source);
        keep(key.clone(), at("addrPicked1", "http://127.0.0.1:9/", 10));
        assert!(known(&source).is_some());
        CHOSEN.lock().unwrap().retain(|(k, _)| *k != key);
        CHOSEN.lock().unwrap().push((key, Some("otherUpload".into())));
        assert!(known(&source).is_none());
    }

    /// P2-1 regression: clean whole downloads via `fill_by` from prepared `quick: true`
    /// addresses reset the quick-403 breaker streak so isolated 403s do not trip it.
    #[test]
    fn prepared_quick_success_resets_quick_403_streak() {
        let _turn = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        quick::again();
        let all = sound(64_000);
        let (url, _) = serve(all.clone(), 0, |_, _| (206, None));

        // 1st isolated quick 403.
        quick::turned_away();
        assert!(!quick::off());

        // 5 clean whole songs fetched via `fill_by` from prepared `quick: true` addresses.
        for i in 0..5 {
            let id = format!("addrQkOk00{i}");
            let (source, cache) = song(&id);
            keep(key_of(&source), Address { quick: true, ..at(&id, &url, all.len() as u64) });
            let sent = fill_by(&cache, &source, true, &mut Vec::new());
            let _ = std::fs::remove_file(&cache.path);
            assert!(sent.is_some() && cache.whole.load(Ordering::Relaxed), "song {i} should arrive whole from prepared address");
        }

        // Another isolated quick 403 must NOT trip the breaker because the 5 clean quick
        // deliveries reset the streak.
        quick::turned_away();
        let tripped = quick::off();
        quick::again();
        assert!(!tripped, "clean prepared quick deliveries should have reset the quick-403 streak");
    }

    /// P2-2 regression: a single song whose prepared `quick: true` address returns 403
    /// falls straight to thorough yt-dlp in `fill_by` without logging a 2nd strike.
    #[test]
    fn prepared_quick_403_falls_straight_to_thorough_without_second_strike() {
        let _turn = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        quick::again();
        WAYS.lock().unwrap().clear();

        let all = sound(16_384);
        let (gone, _) = serve(all.clone(), 0, |_, _| (403, None));
        let id = "addrQk403a1";
        let (source, cache) = song(id);
        keep(key_of(&source), Address { quick: true, ..at(id, &gone, all.len() as u64) });

        // Fake yt-dlp: thorough succeeds with bytes, quick returns 403.
        let quote = if cfg!(windows) { "" } else { "'" };
        FAKE_PAGES.lock().unwrap().push((id.into(), format!("echo {quote}hello audio{quote}")));
        let sent = fill_by(&cache, &source, true, &mut Vec::new());
        let asked_ways: Vec<bool> = WAYS.lock().unwrap().iter().filter(|(asked, _)| asked == id).map(|(_, quick)| *quick).collect();
        let tripped = quick::off();

        FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != id);
        let _ = std::fs::remove_file(&cache.path);
        quick::again();

        assert!(sent.is_some(), "thorough fallback should deliver the song");
        assert_eq!(asked_ways, [false], "prepared quick 403 should fall straight to thorough yt-dlp");
        assert!(!tripped, "a single song hitting 403 on its prepared address must not trip the 2-strike breaker");
    }
}
