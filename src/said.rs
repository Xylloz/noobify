//! What went wrong, said for the person using noobify: what happened and what to do,
//! in place of the raw error a library or a web service gave ("Spotify returned 429
//! for /playlists/…", "Service unavailable { … }", "os error 10060"). Every error
//! shown goes through here, so one written for developers never reaches the screen;
//! the raw text stays behind "Details" for a bug report.
//!
//! A message already written for people (no codes, paths or library names in it) is
//! shown as it is. One that carries the raw error too puts it after `DETAILS` (see
//! `with_details`): the words are shown, the rest goes behind "Details".

/// An error as shown: a headline, what to do about it, and the raw text when it was
/// put in other words.
pub struct Said {
    pub headline: String,
    pub advice: String,
    pub detail: Option<String>,
}

/// What separates a message's words from the raw error it carries.
pub const DETAILS: &str = "\n\nDetails: ";

/// `words` for people, carrying the raw error `raw` for a bug report.
pub fn with_details(words: &str, raw: impl std::fmt::Display) -> String {
    format!("{words}{DETAILS}{raw}")
}

/// Whether `raw` reads like a log line rather than a sentence for people.
fn technical(raw: &str) -> bool {
    let low = raw.to_lowercase();
    const MARKS: [&str; 30] = [
        "error", "status", "os error", "http", "{", "}", "::", "/v1/", "/v2/", "returned ", "code ", "kind:", "io:", "failed to", "panicked", "timeout", "timed out", "dns", "tls", "eof", "expected ", "missing field", "invalid type", "unavailable", "unauthorized", "forbidden", "connection", "spclient", "mercury", "protobuf",
    ];
    MARKS.iter().any(|m| low.contains(m)) || raw.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 3 && matches!(n.as_bytes()[0], b'4' | b'5'))
}

/// Which service `raw` is about, else `service` (what the page is from).
fn who<'a>(raw: &str, service: &'a str) -> &'a str {
    let low = raw.to_lowercase();
    if low.contains("youtube") || low.contains("yt-dlp") {
        "YouTube"
    } else if low.contains("soundcloud") {
        "SoundCloud"
    } else if low.contains("spotify") || low.contains("spclient") || low.contains("mercury") {
        "Spotify"
    } else if low.contains("discogs") {
        "Discogs"
    } else if low.contains("last.fm") || low.contains("lastfm") {
        "Last.fm"
    } else {
        service
    }
}

/// `raw` said for people. `service`: who the page or action depends on ("Spotify",
/// "YouTube"), when the error doesn't say.
pub fn said(raw: &str, service: &str) -> Said {
    let raw = raw.trim();
    if let Some((words, detail)) = raw.split_once(DETAILS.trim_start_matches('\n')) {
        let words = words.trim();
        let (headline, advice) = words.split_once(". ").map_or((words.to_owned(), String::new()), |(h, a)| (h.to_owned(), a.to_owned()));
        return Said { headline, advice, detail: Some(crate::secrets::redacted(detail.trim())) };
    }
    if !technical(raw) {
        return Said { headline: raw.to_owned(), advice: String::new(), detail: None };
    }
    let low = raw.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let code = |c: &str| raw.split(|ch: char| !ch.is_ascii_digit()).any(|n| n == c);
    let who = who(raw, service);
    let (headline, advice) = if has(&["not a bot"]) {
        // YouTube's check on this computer, not a sign-in of the listener's (there is none).
        ("YouTube is limiting noobify for now".to_owned(), concat!("This clears up by itself, usually within minutes. Songs on ", crate::os::this_pc!(), " and from SoundCloud still play.").to_owned())
    } else if has(&["rate-limit", "rate limit", "too many requests"]) || code("429") {
        (format!("{who} is asking noobify to slow down"), "This clears up by itself, usually within a few minutes. Nothing is lost: try again shortly.".to_owned())
    } else if has(&["dns", "resolve", "no such host", "connection refused", "connection reset", "network", "timed out", "timeout", "10060", "11001", "10061", "unreachable", "tls", "connect"]) {
        (format!("Couldn't reach {who}"), "Check that you're connected to the internet, then try again.".to_owned())
    } else if has(&["unauthorized", "invalid_grant", "token", "sign in", "signed in"]) || code("401") {
        (format!("Your {who} sign-in needs renewing"), format!("Sign in to {who} again from the account menu (top right)."))
    } else if has(&["forbidden"]) || code("403") {
        (format!("{who} won't share this with noobify"), "It may be private or not available in your country.".to_owned())
    } else if has(&["not found"]) || code("404") {
        (format!("This isn't on {who} any more"), "It may have been deleted or made private.".to_owned())
    } else if has(&["unavailable", "bad gateway", "internal server"]) || ["500", "502", "503", "504"].iter().any(|c| code(c)) {
        (format!("{who} is having trouble right now"), "It's on their side. Try again in a few minutes.".to_owned())
    } else if has(&["expected ", "missing field", "invalid type", "eof", "json", "protobuf", "decode"]) {
        (format!("{who} answered in a way noobify didn't understand"), "Try again. If it keeps happening, a noobify update will fix it.".to_owned())
    } else {
        ("Something went wrong".to_owned(), "Try again in a moment.".to_owned())
    };
    // (Details are copied into bug reports: no tokens in them.)
    Said { headline, advice, detail: Some(crate::secrets::redacted(raw)) }
}

/// `said` in one line, for small spaces (the player bar, a passing message).
pub fn short(raw: &str, service: &str) -> String {
    let s = said(raw, service);
    if s.advice.is_empty() { s.headline } else { format!("{}. {}", s.headline.trim_end_matches('.'), s.advice) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_said_for_people() {
        let s = said("Spotify returned 429 for /playlists/abc/tracks", "Spotify");
        assert_eq!(s.headline, "Spotify is asking noobify to slow down");
        assert!(s.detail.is_some());
        assert_eq!(said("Service unavailable { status code 503 }", "Spotify").headline, "Spotify is having trouble right now");
        assert_eq!(said("io: Connection refused (os error 10061)", "YouTube").headline, "Couldn't reach YouTube");
        assert_eq!(said("ERROR: [youtube] x: HTTP Error 429: Too Many Requests", "Spotify").headline, "YouTube is asking noobify to slow down");
        // YouTube's bot check names a sign-in, but there's no sign-in of the listener's to renew.
        assert_eq!(said("ERROR: [youtube] HIr8vgRllxc: Sign in to confirm you're not a bot. Use --cookies-from-browser", "YouTube").headline, "YouTube is limiting noobify for now");
        // Already written for people: shown as it is.
        let plain = said("Your friend's listening party is full", "Spotify");
        assert_eq!(plain.headline, "Your friend's listening party is full");
        assert!(plain.detail.is_none() && plain.advice.is_empty());
        assert_eq!(said("Couldn't find anything for that search", "YouTube").headline, "Couldn't find anything for that search");
        // Words for people with the raw error after them: the words, and the rest as details.
        let both = said(&with_details("No sound device to play on. Plug in speakers.", "os error 5"), "Spotify");
        assert_eq!((both.headline.as_str(), both.advice.as_str(), both.detail.as_deref()), ("No sound device to play on", "Plug in speakers.", Some("os error 5")));
        assert_eq!(short(&with_details("Couldn't check for changes.", "timeout"), "Spotify"), "Couldn't check for changes.");
    }
}
