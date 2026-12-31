//! A yt-dlp started before its page is known, for another version of a song picked by
//! hand. Starting is about a second of the two and a half it takes to send a song (it
//! unpacks itself, then loads), and asks nothing of anyone: told to read its pages from
//! its input (`-a -`), it waits there until one is written. One at most, only while
//! "Choose a version" is open and a little after, for that window's song alone; it costs
//! about 60 MB while it waits.

use super::*;
use std::time::Instant;

struct Spare {
    /// The song it is for, by key in the bank.
    key: String,
    /// (Taken out as it is given its page.)
    child: Option<Child>,
    since: Instant,
    /// Started for the quick way, or the thorough one (see `quick`).
    quick: bool,
    /// Started to ask over IPv4 only (see `health`).
    ipv4: bool,
}

impl Drop for Spare {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            crate::procs::kill(&mut child);
            let _ = child.wait();
        }
    }
}

static SPARE: Mutex<Option<Spare>> = Mutex::new(None);
/// How long one waits for its page before it is ended.
const LAPSES: Duration = Duration::from_secs(180);

/// In tests, what is run in place of yt-dlp, and what a video's page is there: the
/// words before its id and after.
#[cfg(test)]
pub(super) static FAKE: Mutex<Option<(String, String, String)>> = Mutex::new(None);

/// What it is told: as `download` tells it, but for the pages.
#[cfg_attr(test, allow(dead_code))]
fn args(quick: bool) -> Vec<String> {
    let mut args = download_args(quick, &[]);
    args.retain(|a| a != "--");
    args.extend(["-a".into(), "-".into()]);
    args
}

#[cfg_attr(test, allow(unused_variables))]
fn started(quick: bool) -> Option<Child> {
    // (Nothing is asked yet, and its page comes from `download`, with a pass of its own; but
    // no yt-dlp is started past the gate.)
    let pass = crate::limits::YOUTUBE_MEDIA.gate().ok()?;
    #[cfg(test)]
    let mut cmd = crate::procs::quiet_cmd(&FAKE.lock().unwrap().as_ref()?.0);
    #[cfg(not(test))]
    let mut cmd = yt_dlp(&pass);
    #[cfg(not(test))]
    cmd.args(args(quick));
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()
}

/// Has one waiting for the song filed under `key`, in place of any other's.
pub(super) fn get_ready(key: String) {
    crate::pool::spawn(move || {
        if SPARE.lock().unwrap().as_ref().is_some_and(|s| s.key == key) || !picker::on(&key) {
            return;
        }
        let (quick, ipv4) = (!quick::off(), health::ipv4_only());
        let Some(child) = started(quick) else { return };
        let since = Instant::now();
        let mut old = SPARE.lock().unwrap().replace(Spare { key: key.clone(), child: Some(child), since, quick, ipv4 });
        drop(old.take());
        // (The window closed while it was started: nothing is left to use it.)
        while picker::on(&key) && since.elapsed() < LAPSES {
            if SPARE.lock().unwrap().as_ref().is_none_or(|s| s.since != since) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let mut spare = SPARE.lock().unwrap();
        let mine = if spare.as_ref().is_some_and(|s| s.since == since) { spare.take() } else { None };
        drop(spare);
        drop(mine);
    });
}

/// The one waiting for this song, given `id`'s page to send; `None` when there is none
/// (or it has gone, or was started for the other way).
pub(super) fn take(key: &str, id: &str, quick: bool) -> Option<Child> {
    use std::io::Write;
    let mut spare = {
        let mut waiting = SPARE.lock().unwrap();
        if waiting.as_ref().is_none_or(|s| s.key != key) {
            return None;
        }
        waiting.take()?
    };
    if spare.quick != quick || spare.ipv4 != health::ipv4_only() {
        return None;
    }
    #[cfg(not(test))]
    let page = watch_url(id);
    #[cfg(test)]
    let page = FAKE.lock().unwrap().as_ref().map(|(_, before, after)| format!("{before}{id}{after}"))?;
    let child = spare.child.as_mut()?;
    let alive = matches!(child.try_wait(), Ok(None));
    // (Its input closed after the page: that is the end of its list.)
    if !alive || !child.stdin.take().is_some_and(|mut to| writeln!(to, "{page}").is_ok()) {
        return None;
    }
    crate::trace("audio: a yt-dlp started ahead takes it");
    spare.child.take()
}

#[cfg(all(test, unix))]
pub(super) fn waiting(key: &str) -> bool {
    SPARE.lock().unwrap().as_ref().is_some_and(|s| s.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told the very same as one started for a song, but where its page comes from.
    #[test]
    fn a_spare_is_told_what_a_download_is() {
        let page = "https://www.youtube.com/watch?v=aaaaaaaaaaa".to_owned();
        for quick in [true, false] {
            let usual = download_args(quick, std::slice::from_ref(&page));
            let (options, pages) = usual.split_at(usual.iter().position(|a| a == "--").unwrap());
            assert_eq!(pages, ["--".to_owned(), page.clone()]);
            assert_eq!(args(quick), [options, &["-a".to_owned(), "-".to_owned()]].concat());
        }
    }
}
