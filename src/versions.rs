//! "Choose a version": the other versions of a song, found as the top bar's search
//! would find them (see `search`). The song is first boiled down to the record it is
//! (its title without "(Official Video)", "[Lyrics]" and featured artists, by its
//! main artists rather than the channel that put it up) and matched to the
//! catalogue's record of it, so that the search finds it everywhere, not only where it
//! came from: searched as an upload's title is written, other places find little.
//! While YouTube limits noobify, its uploads are left out and nothing is asked of it.

use crate::api::Track;
use crate::arrange::Place;
use crate::lyrics::norm;
use std::sync::Arc;

/// The record a song is, as searched for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub title: String,
    /// Its main artists, the first leading.
    pub artists: Vec<String>,
    /// Those only featured ("feat. Pusha T").
    pub featured: Vec<String>,
}

impl Release {
    /// The words the top bar would be given: "artist title".
    pub fn query(&self) -> String {
        format!("{} {}", self.artists.first().map(String::as_str).unwrap_or_default(), self.title).trim().to_owned()
    }
}

/// Words that say a take is another take of the song (kept: a remix's versions are
/// the remix's), and that a bracket or a dash's tail is part of the title.
const TAKES: [&str; 26] = [
    "remix", "live", "acoustic", "unplugged", "slowed", "sped up", "reverb", "nightcore", "instrumental", "acapella", "a cappella", "cover", "demo", "rework", "bootleg", "flip", "vip", "edit", "version", "interlude", "intro", "outro", "reprise", "part", "pt", "vol",
];

/// Words that say a bracket or a dash's tail is about the upload or the edition, not
/// the song: dropped.
const NOISE: [&str; 44] = [
    "official", "oficial", "video", "audio", "lyric", "lyrics", "letra", "visualizer", "visualiser", "mv", "m/v", "hd", "hq", "4k", "1080p", "720p", "remaster", "remastered", "explicit", "clean", "radio edit", "single edit", "album version", "single version", "radio version", "original version", "explicit version", "clean version", "video version", "mono", "stereo", "bonus track", "prod", "directed", "dir.", "from", "color coded", "subtitulado", "traducida", "sub español", "full song", "out now", "premiere", "original mix",
];

/// Whether `text` says `word` (as words, not inside another: "live" is not in "olive").
fn says(text: &str, word: &str) -> bool {
    let low = format!(" {} ", text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '/' || c == '.' { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "));
    let word = word.trim_end_matches('.');
    low.contains(&format!(" {word} ")) || low.contains(&format!(" {word}. "))
}

fn noise(text: &str) -> bool {
    NOISE.iter().any(|w| says(text, w))
}

/// A bracket's or a dash's tail ("Taylor's Version", "Live at Wembley") that is part
/// of the title. Noise said with it ("Official Video Remastered") drops it; a take's
/// word keeps it, but not one of noise's own ("Radio Edit", "Album Version").
fn take(text: &str) -> bool {
    let low = text.to_lowercase();
    let edition = NOISE.iter().filter(|w| w.contains(' ')).any(|w| low.contains(w));
    !edition && TAKES.iter().any(|w| says(text, w)) && !(noise(text) && !says(text, "remix") && !says(text, "live"))
}

/// Noise an upload's title can end with, without brackets.
const TRAILING: [&str; 13] = ["official", "oficial", "video", "audio", "lyrics", "lyric", "letra", "visualizer", "hd", "hq", "4k", "mv", "explicit"];

/// Where featured artists are named.
const FEATURING: [&str; 6] = ["feat.", "feat", "ft.", "ft", "featuring", "with"];

/// The names after "feat." in `text`, if it starts so.
fn featuring(text: &str) -> Option<Vec<String>> {
    // (ASCII letters only: a whole lowercase can be longer than what it is of, "İ" is, and
    // its places are then not `text`'s.)
    let low = text.trim().to_ascii_lowercase();
    let word = FEATURING.iter().find(|w| low.starts_with(*w) && low[w.len()..].starts_with([' ', '.']))?;
    let names = text.trim()[word.len()..].trim_start_matches('.').trim();
    Some(names_in(names))
}

/// Names in a list of them: "A, B & C".
fn names_in(text: &str) -> Vec<String> {
    let mut names = vec![text.to_owned()];
    for sep in [", ", " & ", " and ", " x ", " X ", " × "] {
        names = names.iter().flat_map(|n| n.split(sep).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    names.into_iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect()
}

/// Cuts "feat. X" off the end of `text` (outside brackets): (what is left, X's names).
fn cut_featuring(text: &str) -> (String, Vec<String>) {
    let low = text.to_ascii_lowercase();
    let at = FEATURING.iter().filter(|w| **w != "with").filter_map(|w| low.find(&format!(" {w} "))).min();
    match at {
        Some(at) if text.is_char_boundary(at) => (text[..at].trim().to_owned(), featuring(&text[at..]).unwrap_or_default()),
        _ => (text.trim().to_owned(), Vec::new()),
    }
}

/// Characters kept in a title: letters and figures in any script, and the marks a
/// title or a name has ("SAD!", "¥$", "Feel Good Inc."), not emoji or ornaments.
fn kept(c: char) -> bool {
    c.is_alphanumeric() || c.is_whitespace() || "-–—'’\"“”&,.!?()[]{}【】「」『』$¥€£/:;+#@*%=~_|×".contains(c)
}

/// The brackets in `text` sorted out: noise dropped, featured artists taken out, and
/// takes kept; for a record, what isn't known as noise is kept too ("(I Can't Get
/// No) Satisfaction"). "【MV】" and the like go the same way.
fn brackets(text: &str, record: bool, featured: &mut Vec<String>) -> String {
    let (mut out, mut inner, mut depth) = (String::new(), String::new(), 0u32);
    for c in text.chars() {
        match c {
            '(' | '[' | '{' | '【' => {
                if depth == 0 {
                    inner.clear();
                } else {
                    inner.push(c);
                }
                depth += 1;
            }
            ')' | ']' | '}' | '】' if depth > 0 => {
                depth -= 1;
                if depth > 0 {
                    inner.push(c);
                    continue;
                }
                if let Some(names) = featuring(&inner) {
                    featured.extend(names);
                } else if take(&inner) || (record && !noise(&inner)) {
                    out.push_str(&format!(" ({})", inner.trim()));
                }
            }
            _ if depth > 0 => inner.push(c),
            _ => out.push(c),
        }
    }
    out
}

/// Words only ever about an upload, never about the song or which take of it is
/// heard: "(Official Music Video)", "[HQ]", "【MV】", "(Visualizer)", "(Lyrics)".
/// Unlike `NOISE`, nothing that tells takes or editions apart: "Remastered",
/// "Explicit", "Radio Edit", "Mono" and "prod." say something of what is heard.
const UPLOAD: [&str; 19] = ["official", "oficial", "video", "videoclip", "audio", "lyric", "lyrics", "letra", "visualizer", "visualiser", "mv", "m/v", "hd", "hq", "4k", "1080p", "720p", "60fps", "premiere"];

/// Words said with those ("Official Music Video", "Full Video HD", "Lyrics On
/// Screen", "4K Upgrade") that make nothing noise on their own ("(Music)").
const UPLOAD_ALSO: [&str; 12] = ["music", "musical", "full", "new", "with", "on", "screen", "the", "and", "upgrade", "out", "now"];

/// Words that keep a "| …" tail on a title, besides a take's (`TAKES`): they say
/// which take or edition it is ("| A COLORS SHOW", "| Tiny Desk Concert").
const TAIL_KEEPS: [&str; 14] = ["remaster", "remastered", "explicit", "clean", "session", "sessions", "show", "concert", "performance", "feat", "ft", "featuring", "mix", "tiny desk"];

/// The words of `text`, lowered: letters and figures in any script ("m/v" one word).
fn words_of(text: &str) -> Vec<String> {
    let low = text.to_lowercase();
    let mut words = Vec::new();
    for w in low.split(|c: char| !(c.is_alphanumeric() || c == '/')).filter(|w| !w.is_empty()) {
        if w == "m/v" {
            words.push(w.to_owned());
        } else {
            words.extend(w.split('/').filter(|w| !w.is_empty()).map(str::to_owned));
        }
    }
    words
}

/// Whether `text` (a bracket's inside, a dash's tail) is only about the upload.
fn upload_only(text: &str) -> bool {
    let words = words_of(text);
    !words.is_empty() && words.iter().all(|w| UPLOAD.contains(&w.as_str()) || UPLOAD_ALSO.contains(&w.as_str())) && words.iter().any(|w| UPLOAD.contains(&w.as_str()))
}

/// A song title without what is only about its upload, for showing it where it
/// doesn't fit (the song's own name is never changed): brackets of nothing but that
/// ("(Official Music Video)", "[HQ]", "【MV】"), a dash's tail of it ("- Official
/// Video"), the same said at the end without brackets ("Official Music Video"), and
/// "| …" tails ("| HD", "| Trap Nation") unless they say which take it is ("| Live at
/// Wembley", "| A COLORS SHOW"). "(feat. …)", "(Remix)", "(Live)", "(Acoustic)",
/// "(Slowed)", "(Sped Up)", "(Remastered 2011)" and every bracket not wholly the
/// upload's stay. A title of nothing else is given back whole.
pub fn without_upload_noise(title: &str) -> String {
    // Brackets of nothing but the upload (the outermost, with all inside them).
    let mut out = String::new();
    let (mut open, mut depth) = (0usize, 0u32);
    for (i, c) in title.char_indices() {
        match c {
            '(' | '[' | '{' | '【' => {
                if depth == 0 {
                    open = i;
                }
                depth += 1;
            }
            ')' | ']' | '}' | '】' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let whole = &title[open..i + c.len_utf8()];
                    let inner = &title[open + title[open..].chars().next().map_or(0, char::len_utf8)..i];
                    out.push_str(if upload_only(inner) { " " } else { whole });
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    // A bracket left open is the title's own.
    if depth > 0 {
        out.push_str(&title[open..]);
    }
    // "| …" tails, but those saying which take it is.
    let mut parts = out.split(" | ");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if out.trim().is_empty() || TAKES.iter().chain(TAIL_KEEPS.iter()).any(|w| says(part, w)) {
            out = format!("{out} | {part}");
        }
    }
    // A dash's tail of nothing but the upload ("- Lyric Video"), of two words or more:
    // one alone may be the song's name ("India.Arie - Video").
    let mut parts = dashes_kept(&out);
    while parts.len() > 2 && upload_only(&parts[parts.len() - 1]) && words_of(&parts[parts.len() - 1]).len() >= 2 {
        parts.truncate(parts.len() - 2);
    }
    let out = parts.concat();
    // The same said at the end without brackets, "Official" with it: "M83 'Midnight
    // City' Official video", "YOASOBI「アイドル」Official Music Video".
    let mut spans = Vec::new();
    let mut at = None;
    for (i, c) in out.char_indices().chain(std::iter::once((out.len(), ' '))) {
        match (c.is_alphanumeric() || c == '/', at) {
            (true, None) => at = Some(i),
            (false, Some(start)) => {
                spans.push((start, out[start..i].to_lowercase()));
                at = None;
            }
            _ => {}
        }
    }
    let said = spans.iter().rev().take_while(|(_, w)| UPLOAD.contains(&w.as_str()) || UPLOAD_ALSO.contains(&w.as_str())).count();
    let run = &spans[spans.len() - said..];
    let out = if said >= 2 && said < spans.len() && run.iter().any(|(_, w)| w == "official" || w == "oficial") { &out[..run[0].0] } else { &out[..] };
    let shown = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = shown.trim_start_matches(|c: char| c.is_whitespace() || "-–—|:~_,;".contains(c)).trim_end_matches(|c: char| c.is_whitespace() || "-–—|:~_,;([{【".contains(c));
    if shown.is_empty() { title.to_owned() } else { shown.to_owned() }
}

/// `text` cut at each dash between words, the dashes kept: [part, dash, part, …].
fn dashes_kept(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((at, dash)) = [" - ", " – ", " — ", " -- "].iter().filter_map(|d| rest.find(d).map(|at| (at, *d))).min() {
        parts.push(rest[..at].to_owned());
        parts.push(dash.to_owned());
        rest = &rest[at + dash.len()..];
    }
    parts.push(rest.to_owned());
    parts
}

/// One space between words, and no stray marks at the ends.
fn tidy(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| " -–—|:~_\"“”'’「」『』".contains(c)).trim().to_owned()
}

/// A title boiled down: brackets sorted out (see `brackets`), "feat." taken out, and
/// a dash's tail that is noise ("- Remastered 2011", "- official music video") dropped
/// (one that is a take is kept, in brackets).
fn title_of(text: &str, record: bool, featured: &mut Vec<String>) -> String {
    let text: String = text.chars().filter(|&c| kept(c)).collect();
    let text = brackets(&text, record, featured);
    let text = text.split('|').next().unwrap_or_default().to_owned();
    let mut parts = dashes(&text);
    let mut title = parts.remove(0);
    for part in parts {
        if take(&part) {
            title = format!("{} ({})", title.trim(), part.trim());
        } else if !noise(&part) {
            title = format!("{} - {}", title.trim(), part.trim());
        }
    }
    let (title, more) = cut_featuring(&title);
    featured.extend(more);
    // An upload's noise said without brackets at the end: "Song Official Video".
    let mut words: Vec<&str> = title.split_whitespace().collect();
    while !record && words.len() > 1 && words.last().is_some_and(|w| TRAILING.iter().any(|n| w.trim_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case(n))) {
        words.pop();
    }
    tidy(&words.join(" "))
}

/// `text` cut at each dash between words.
fn dashes(text: &str) -> Vec<String> {
    let mut parts = vec![text.to_owned()];
    for dash in [" - ", " – ", " — ", " -- ", " ~ "] {
        parts = parts.iter().flat_map(|p| p.split(dash).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    parts.retain(|p| !p.trim().is_empty());
    if parts.is_empty() {
        parts.push(String::new());
    }
    parts
}

/// The artist a channel's name says, and whether it surely is the artist's own:
/// "Rick Astley - Topic", "DrakeVEVO" ("JuiceWRLDVEVO" is Juice WRLD).
fn channel(name: &str) -> (String, bool) {
    let name = name.trim();
    if let Some(artist) = name.strip_suffix(" - Topic") {
        return (artist.trim().to_owned(), true);
    }
    for suffix in ["VEVO", "Vevo", "vevo"] {
        if let Some(artist) = name.strip_suffix(suffix).filter(|a| !a.trim().is_empty()) {
            let artist = artist.trim();
            // Run together as VEVO's channels are: spaced again at each capital that follows a small letter.
            let spaced = if artist.contains(' ') {
                artist.to_owned()
            } else {
                let mut out = String::new();
                let mut last: Option<char> = None;
                for c in artist.chars() {
                    if c.is_uppercase() && last.is_some_and(char::is_lowercase) {
                        out.push(' ');
                    }
                    out.push(c);
                    last = Some(c);
                }
                out
            };
            return (channel(&spaced).0, true);
        }
    }
    for suffix in [" Official Artist Channel", " Official Channel", " Official", "Official", " Music Official"] {
        if let Some(artist) = name.strip_suffix(suffix).filter(|a| !a.trim().is_empty()) {
            return (artist.trim().to_owned(), true);
        }
    }
    (name.to_owned(), false)
}

/// The main artists in an artist's credit, and those it says are featured.
fn credit_of(text: &str) -> (Vec<String>, Vec<String>) {
    let text = brackets(text, false, &mut Vec::new());
    let (main, featured) = cut_featuring(&text);
    // Not cut at commas or "&": "Tyler, The Creator" and "Earth, Wind & Fire" are one.
    let mut names = vec![main];
    for sep in [" x ", " X ", " × ", " vs. ", " vs "] {
        names = names.iter().flat_map(|n| n.split(sep).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    (names.into_iter().map(|n| tidy(&n)).filter(|n| !n.is_empty()).collect(), featured)
}

/// Whether two artists' names are the same artist.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && !b.is_empty() && (a == b || crate::catalog::same_artist(&a, &b))
}

/// The record a song is, from what the song says of itself (nothing is asked).
pub fn release_of(t: &Track) -> Release {
    let upload = (crate::youtube::is_video(&t.uri) || crate::youtube::is_sound(&t.uri)) && t.uploader.is_empty();
    // A file with no tags is named as an upload is ("Artist - Song").
    let untagged = crate::local::is_local(&t.uri) && t.artists.trim().is_empty();
    let mut featured = Vec::new();
    if !upload && !untagged {
        // A record (or an upload whose record is known): its credits are its artists.
        let title = title_of(&t.name, true, &mut featured);
        let mut artists: Vec<String> = if t.credits.is_empty() { credit_of(&t.artists).0 } else { t.credits.iter().map(|c| c.0.trim().to_owned()).collect() };
        if t.credits.is_empty() {
            featured.extend(credit_of(&t.artists).1);
        }
        // Those the title says are featured aren't its main artists, unless that's all of them.
        let main: Vec<String> = artists.iter().filter(|a| !featured.iter().any(|f| same(f, a))).cloned().collect();
        if !main.is_empty() {
            artists = main;
        }
        return finish(title, artists, featured);
    }
    let (by, sure) = channel(&t.artists);
    let name: String = t.name.chars().filter(|&c| kept(c)).collect();
    let base = brackets(&name, false, &mut featured);
    let base = tidy(base.split('|').next().unwrap_or_default());
    // "Artist - Song", or the other way round when the channel is named on the right.
    let parts = dashes(&base);
    if parts.len() > 1 {
        let (left, right) = (parts[0].clone(), parts[1..].join(" - "));
        let channel_right = same(credit_of(&right).0.first().map(String::as_str).unwrap_or_default(), &by) && !same(credit_of(&left).0.first().map(String::as_str).unwrap_or_default(), &by);
        let (credit, title) = if channel_right { (right, left) } else { (left, right) };
        let (artists, more) = credit_of(&credit);
        featured.extend(more);
        let title = title_of(&title, false, &mut featured);
        return finish(title, artists, featured);
    }
    // Artist "Song", or Artist「Song」.
    for (open, close) in [('"', '"'), ('“', '”'), ('「', '」'), ('『', '』'), ('\'', '\'')] {
        if let Some((before, rest)) = base.split_once(open)
            && let Some((inside, after)) = rest.split_once(close)
            && !before.trim().is_empty()
            && !inside.trim().is_empty()
            // (An apostrophe only as a quote: "Don't" and "Guns N' Roses" are not.)
            && (open != '\'' || before.ends_with(' '))
        {
            let (artists, more) = credit_of(before);
            featured.extend(more);
            featured.extend(cut_featuring(&format!("x {after}")).1);
            let title = title_of(inside, false, &mut featured);
            return finish(title, artists, featured);
        }
    }
    // Only the channel to go on for the artist.
    let _ = sure;
    let title = title_of(&base, false, &mut featured);
    finish(title, credit_of(&by).0, featured)
}

fn finish(title: String, artists: Vec<String>, featured: Vec<String>) -> Release {
    let mut seen: Vec<String> = Vec::new();
    let featured = featured.into_iter().map(|f| tidy(&f)).filter(|f| !f.is_empty() && !artists.iter().any(|a| same(a, f)) && !seen.contains(f) && { seen.push(f.clone()); true }).collect();
    Release { title, artists, featured }
}

/// The record a song is, matched to the catalogue's record of it when that has one
/// (its title and main artists as the label released them), else as `release_of`
/// makes it out. Asks the catalogue once (kept a week: see `catalog`).
pub fn canonical(t: &Track) -> Release {
    let own = release_of(t);
    let Some(lead) = own.artists.first() else { return own };
    // (A record, or a file's tags, already say it; so does an upload whose record is known.)
    let upload = (crate::youtube::is_video(&t.uri) || crate::youtube::is_sound(&t.uri)) && t.uploader.is_empty();
    if own.title.is_empty() || !upload {
        return own;
    }
    // When the artist is only the channel's name, the record has to be as long as the
    // song too, give or take a few seconds (as `want_record` has it).
    let (by, surely) = channel(&t.artists);
    let sure = surely || own.artists.iter().any(|a| !same(a, &by));
    let fits = |r: &Track| sure || (t.duration_ms > 0 && r.duration_ms.abs_diff(t.duration_ms) <= 6_000);
    match crate::catalog::find(lead, &own.title).filter(fits) {
        Some(record) => {
            let found = release_of(&record);
            // (Its featured artists as the song named them, when the record leaves them out.)
            let mut featured = found.featured.clone();
            featured.extend(own.featured.iter().filter(|f| !found.featured.iter().any(|g| same(g, f))).cloned());
            finish(found.title, found.artists, featured)
        }
        None => own,
    }
}

/// One version of a song, as found.
#[derive(Clone)]
pub struct Version {
    pub track: Track,
    pub place: Place,
    /// The one the song plays from now.
    pub current: bool,
}

/// What a lookup found.
#[derive(Clone, Default)]
pub struct Found {
    /// The words searched for.
    pub query: String,
    /// The current version first, then the rest as the search ranks them.
    pub versions: Vec<Version>,
    /// YouTube was limiting noobify: its uploads are left out, and it wasn't asked.
    pub youtube_left_out: bool,
}

/// The upload a version is, as the song bank names it: a YouTube video's id, or a
/// SoundCloud track's uri. `None` for a record or a file.
pub fn upload_id(t: &Track) -> Option<String> {
    if crate::youtube::is_video(&t.uri) {
        Some(t.uri.trim_start_matches("youtube:").to_owned())
    } else if crate::youtube::is_sound(&t.uri) {
        Some(t.uri.clone())
    } else {
        None
    }
}

/// Whether a version is the record as it was made (`true`) or cleaned up (`false`), as its
/// catalogue, YouTube Music or its own title says; `None` when nothing does. What tells
/// two rows of one title, artist and length apart.
pub fn explicitly(t: &Track) -> Option<bool> {
    const CLEANED: [&str; 9] = ["clean", "clean version", "radio edit", "radio version", "tv edit", "censored", "edited", "bleeped", "family friendly"];
    let bracketed = t.name.split(['(', '[', '{', '|']).skip(1).chain(t.name.rsplit_once(" - ").map(|(_, tail)| tail)).map(str::to_lowercase).collect::<Vec<_>>();
    let titled = |words: &[&str]| bracketed.iter().any(|b| words.iter().any(|w| b.split(|c: char| !c.is_alphanumeric() && c != ' ').any(|part| part.split_whitespace().collect::<Vec<_>>().join(" ") == *w)));
    if titled(&CLEANED) {
        return Some(false);
    }
    if t.explicit || titled(&["explicit", "explicit version", "explicit audio", "uncensored", "dirty", "dirty version"]) {
        return Some(true);
    }
    upload_id(t).and_then(|id| crate::youtube::marked(&id))
}

/// `explicitly`, for a row of `all`. A catalogue marks every song that isn't explicit the
/// same way (`Track::clean`), cleaned up or with nothing to clean: it is the cleaned-up
/// one only beside its explicit twin, the same title, artist and length.
pub fn explicitly_among(t: &Track, all: &[Version]) -> Option<bool> {
    let norm = crate::lyrics::norm;
    let twin = |o: &Track| explicitly(o) == Some(true) && norm(&o.name) == norm(&t.name) && norm(&o.artists) == norm(&t.artists) && o.duration_ms.abs_diff(t.duration_ms) <= 3_000;
    explicitly(t).or_else(|| (t.clean && all.iter().any(|v| twin(&v.track))).then_some(false))
}

/// The versions in the order shown: the one heard now first (the song itself when the
/// search did not turn it up), then the search's songs (the records, then YouTube's),
/// then SoundCloud's, then the files here, each once. YouTube's only with `youtube`.
/// `now` is the upload the song is heard from (see `youtube::heard_upload`).
pub fn merge(own: &Track, now: Option<&str>, songs: Vec<Track>, sounds: Vec<Track>, files: Vec<Track>, youtube: bool) -> Vec<Version> {
    let mut out: Vec<Version> = Vec::new();
    for t in songs.into_iter().chain(sounds).chain(files) {
        let place = Place::of(&t.uri);
        if (place == Place::YouTube && !youtube) || out.iter().any(|v| v.track.uri == t.uri) {
            continue;
        }
        out.push(Version { track: t, place, current: false });
    }
    // One is current: the upload heard now when it is among them (the song's record
    // and its own audio are both there, among a song's versions), else the song itself.
    let heard = now.and_then(|now| out.iter().position(|v| upload_id(&v.track).as_deref() == Some(now)));
    match heard.or_else(|| out.iter().position(|v| v.track.uri == own.uri)) {
        Some(at) => {
            let mut v = out.remove(at);
            v.current = true;
            out.insert(0, v);
        }
        None => out.insert(0, Version { track: own.clone(), place: Place::of(&own.uri), current: true }),
    }
    out
}

/// The files here that answer `query` as a search would: every word of it in the
/// song's title or artists (give or take a slip of the keys).
pub fn files_for(query: &str, files: Vec<Track>) -> Vec<Track> {
    let words: Vec<String> = query.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    files
        .into_iter()
        .filter(|t| {
            let said: Vec<String> = format!("{} {}", t.name, t.artists).split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
            words.iter().all(|w| said.iter().any(|s| crate::catalog::near(w, s)))
        })
        .collect()
}

/// What a lookup was answered, before any of it is measured against the song.
#[derive(Clone, Default)]
struct Looked {
    songs: Vec<Track>,
    sounds: Vec<Track>,
}

/// The words of a lookup however they were written, for telling whether two are the same
/// ("Imogen Heap - Headlock", "imogen heap  headlock").
fn norm_words(query: &str) -> String {
    query.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The lookups of late, by their words and whether YouTube was among those asked: the
/// window opened, closed and opened again for a song, or for two copies of it, asks
/// everyone once. One being asked is waited for rather than asked beside.
struct Looks {
    all: std::sync::Mutex<Vec<(Words, Slot)>>,
    /// How long an answer is good for.
    good: std::time::Duration,
}

type Words = (String, bool);
/// One lookup's answer and when it came: held while it is being asked.
type Slot = Arc<std::sync::Mutex<Option<(std::time::Instant, Looked)>>>;

static LOOKS: Looks = Looks::new(std::time::Duration::from_secs(10 * 60));

impl Looks {
    const fn new(good: std::time::Duration) -> Self {
        Self { all: std::sync::Mutex::new(Vec::new()), good }
    }

    /// The answer for these words: the one there is, or `ask`'s. One that failed or found
    /// nothing is not kept.
    fn look(&self, words: Words, ask: impl FnOnce() -> Result<Looked, String>) -> Result<Looked, String> {
        let slot = {
            let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            match all.iter().find(|(w, _)| *w == words) {
                Some((_, slot)) => slot.clone(),
                None => {
                    if all.len() >= 30 {
                        all.remove(0);
                    }
                    let slot = Slot::default();
                    all.push((words, slot.clone()));
                    slot
                }
            }
        };
        let mut answer = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, looked)) = answer.as_ref().filter(|(at, _)| at.elapsed() < self.good) {
            return Ok(looked.clone());
        }
        let looked = ask()?;
        if !looked.songs.is_empty() || !looked.sounds.is_empty() {
            *answer = Some((std::time::Instant::now(), looked.clone()));
        }
        Ok(looked)
    }
}

/// Looks for a song's versions: with `query`, for those words, as typed; without, for
/// the record the song is (see `canonical`). As the top bar's search finds them, but
/// with nothing asked of YouTube while it limits noobify, and every upload it answers
/// kept, the record's own audio too (see `search::every_version`).
pub fn look(src: Arc<dyn crate::search::Sources>, own: &Track, query: Option<String>, files: impl FnOnce() -> Vec<Track>) -> Result<Found, String> {
    let query = query.map(|q| q.trim().to_owned()).filter(|q| !q.is_empty()).unwrap_or_else(|| canonical(own).query());
    let youtube = !crate::youtube::refused() && !crate::limits::YOUTUBE_BROWSE.limited();
    let looked = LOOKS.look((norm_words(&query), youtube), || {
        // (Which of the records are explicit, only YouTube Music says: see `explicitly`.)
        let marks = youtube.then(|| {
            let query = query.clone();
            crate::pool::spawn(move || crate::youtube::learn_marks(&query))
        });
        let (songs, sounds) = crate::search::every_version(src, &query, youtube)?;
        let sounds = sounds.join().unwrap_or_default();
        if let Some(marks) = marks {
            let _ = marks.join();
        }
        Ok(Looked { songs: songs.tracks, sounds })
    })?;
    let Looked { songs, sounds } = looked;
    let files = files_for(&query, files());
    let now = crate::youtube::heard_upload(own);
    Ok(Found { versions: merge(own, now.as_deref(), songs, sounds, files, youtube), query, youtube_left_out: !youtube })
}

/// The files here, not missing, for `look`.
pub fn files_here() -> Vec<Track> {
    crate::local::all().into_iter().filter(|t| !crate::local::missing(&t.uri)).collect()
}

/// The versions shown on a tab (`None`: all of them), in the order chosen: as ranked,
/// or (`by_length`) the closest to the song's length first. The current one leads.
pub fn shown(versions: &[Version], tab: Option<Place>, by_length: bool, secs: u32) -> Vec<usize> {
    let mut shown: Vec<usize> = (0..versions.len()).filter(|&i| versions[i].current || tab.is_none_or(|p| versions[i].place == p)).collect();
    if by_length {
        shown.sort_by_key(|&i| (!versions[i].current, (versions[i].track.duration_ms / 1000).abs_diff(secs)));
    }
    shown
}

/// How many versions each place has (the current one aside), in `Place::ALL`'s order.
pub fn counts(versions: &[Version]) -> [usize; 5] {
    let mut n = [0; 5];
    for v in versions.iter().filter(|v| !v.current) {
        if let Some(i) = Place::ALL.iter().position(|p| *p == v.place) {
            n[i] += 1;
        }
    }
    n
}

/// Whether a version's length is close to the song's: a few seconds either way.
pub fn close_length(secs: u32, other: u32) -> bool {
    secs > 0 && other > 0 && secs.abs_diff(other) <= 3
}

/// "Try the next one": the next upload in `order` after the current one that the song
/// hasn't been heard from (`tried`), round to the start; with every one tried, the
/// first that isn't the current one. (Only uploads: they become the song's audio.)
pub fn next_of(versions: &[Version], order: &[usize], tried: &[String]) -> Option<usize> {
    let uploads: Vec<usize> = order.iter().copied().filter(|&i| upload_id(&versions[i].track).is_some()).collect();
    let from = order.iter().position(|&i| versions[i].current).map_or(0, |at| at + 1);
    let after: Vec<usize> = order[from.min(order.len())..].iter().chain(&order[..from.min(order.len())]).copied().filter(|i| uploads.contains(i)).collect();
    after
        .iter()
        .copied()
        .find(|&i| !versions[i].current && upload_id(&versions[i].track).is_some_and(|id| !tried.contains(&id)))
        .or_else(|| after.iter().copied().find(|&i| !versions[i].current))
}

/// The "Choose a version" window's state.
pub struct Dialog {
    pub track: Track,
    /// The search field.
    pub query: String,
    /// What the field was filled with: while it reads so, the record the lookup
    /// matched fills it instead.
    pub filled: String,
    /// The lookup's answer, once it is here.
    pub found: Option<Result<Found, String>>,
    /// Which lookup is wanted (an older one's answer is let go of).
    pub turn: u64,
    pub tab: Option<Place>,
    pub by_length: bool,
    /// What is got ready while the window is open (see `youtube::picker`): held, and let
    /// go of with it.
    pub _picker: Option<crate::youtube::picker::Picker>,
    /// The version the pointer is on, and when it has rested there long enough.
    pub rests: Option<(String, std::time::Instant)>,
    /// The last one it rested on so.
    pub got_ready: Option<String>,
}

/// How long the pointer rests on a version before it is got ready.
pub const RESTS: std::time::Duration = std::time::Duration::from_millis(250);

/// The versions likeliest to be picked: YouTube's first, as listed. (A SoundCloud one
/// has nothing to get ready, and a record or a file is no upload.)
pub fn likely(versions: &[Version]) -> Vec<String> {
    versions.iter().filter(|v| !v.current && v.place == Place::YouTube).filter_map(|v| upload_id(&v.track)).take(crate::youtube::picker::FIRST).collect()
}

impl Dialog {
    pub fn new(track: Track) -> Self {
        let query = release_of(&track).query();
        Self { track, filled: query.clone(), query, found: None, turn: 0, tab: None, by_length: false, _picker: None, rests: None, got_ready: None }
    }

    /// The pointer is on this version (`None`: on none): the id of one to get ready now
    /// that it has rested there, said once.
    pub fn rested(&mut self, on: Option<String>, now: std::time::Instant) -> Option<String> {
        if self.rests.as_ref().map(|r| &r.0) != on.as_ref() {
            self.rests = on.filter(|id| self.got_ready.as_ref() != Some(id)).map(|id| (id, now + RESTS));
        }
        let (id, _) = self.rests.take_if(|(_, due)| now >= *due)?;
        self.got_ready = Some(id.clone());
        Some(id)
    }

    /// A lookup's answer: shown if it is the one wanted.
    pub fn answered(&mut self, turn: u64, found: Result<Found, String>) {
        if turn != self.turn {
            return;
        }
        if let Ok(f) = &found
            && self.query == self.filled
        {
            (self.query, self.filled) = (f.query.clone(), f.query.clone());
        }
        self.found = Some(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::tests::{Canned, song};

    /// A letter whose lowercase is longer than it is ("İ") before "feat." moves nothing:
    /// the names and what is left are cut where they are.
    #[test]
    fn letters_that_grow_in_lowercase_dont_move_the_cut() {
        assert_eq!(cut_featuring("İİİ feat. Ayşe"), ("İİİ".to_owned(), vec!["Ayşe".to_owned()]));
        assert_eq!(cut_featuring("İSTANBUL İÇİN FT. Ada & İnci"), ("İSTANBUL İÇİN".to_owned(), vec!["Ada".to_owned(), "İnci".to_owned()]));
        assert_eq!(cut_featuring("İİİİİİİİ"), ("İİİİİİİİ".to_owned(), Vec::new()));
        assert_eq!(featuring("Feat. İlhan"), Some(vec!["İlhan".to_owned()]));
        assert_eq!(featuring("İ"), None);
    }

    fn video(name: &str, channel: &str) -> Track {
        Track { uri: "youtube:aaaaaaaaaaa".into(), name: name.into(), artists: channel.into(), duration_ms: 200_000, ..Default::default() }
    }

    fn record(name: &str, credits: &[&str]) -> Track {
        Track { uri: "spotify:track:1".into(), name: name.into(), artists: credits.join(", "), credits: credits.iter().map(|c| (c.to_string(), String::new())).collect(), duration_ms: 200_000, ..Default::default() }
    }

    /// (title, main artists, featured)
    fn of(t: &Track) -> (String, Vec<String>, Vec<String>) {
        let r = release_of(t);
        (r.title, r.artists, r.featured)
    }

    fn want(title: &str, artists: &[&str], featured: &[&str]) -> (String, Vec<String>, Vec<String>) {
        (title.into(), artists.iter().map(|s| s.to_string()).collect(), featured.iter().map(|s| s.to_string()).collect())
    }

    /// The version the pointer rests on is got ready once it has rested there, and once;
    /// those passed over never.
    #[test]
    fn a_version_rested_on_is_got_ready_once() {
        let mut d = Dialog::new(record("Glass", &["Nova Kade"]));
        let began = std::time::Instant::now();
        let on = |id: &str| Some(id.to_owned());
        assert_eq!(d.rested(on("a"), began), None);
        assert_eq!(d.rested(on("b"), began + RESTS / 2), None);
        assert_eq!(d.rested(on("b"), began + RESTS), None, "counted from another version");
        assert_eq!(d.rested(on("b"), began + RESTS * 2), on("b"));
        assert_eq!(d.rested(on("b"), began + RESTS * 9), None);
        assert_eq!(d.rested(None, began + RESTS * 10), None);
        assert!(d.rests.is_none());
    }

    /// A catalogue's song that isn't explicit is the cleaned-up one only beside its
    /// explicit twin: alone, or beside another song, artist or length, nothing is said.
    #[test]
    fn a_song_is_clean_only_beside_its_explicit_twin() {
        let t = |name: &str, artists: &str, secs: u32, explicit: bool| Track { uri: format!("spotify:track:{name}{secs}{explicit}"), name: name.into(), artists: artists.into(), duration_ms: secs * 1000, explicit, clean: !explicit, ..Default::default() };
        let among = |others: &[Track], t: &Track| {
            let all: Vec<Version> = others.iter().chain([t]).map(|t| Version { track: t.clone(), place: Place::Spotify, current: false }).collect();
            explicitly_among(t, &all)
        };
        let song = t("Glass", "Nova Kade", 200, false);
        assert_eq!(among(&[], &song), None);
        assert_eq!(among(&[t("Glass", "Nova Kade", 201, false)], &song), None);
        assert_eq!(among(&[t("Harbor", "Nova Kade", 200, true), t("Glass", "Ferro", 200, true), t("Glass", "Nova Kade", 260, true)], &song), None);
        let twin = t("Glass", "Nova Kade", 201, true);
        assert_eq!(among(&[twin.clone()], &song), Some(false));
        assert_eq!(among(&[song], &twin), Some(true));
    }

    /// Two rows alike in every word shown are told apart by what is known of each, and
    /// nothing is said of one nobody marked.
    #[test]
    fn an_explicit_version_and_its_clean_twin_are_told_apart() {
        let t = |name: &str| Track { uri: "youtube:vsSaysTest1".into(), name: name.into(), ..Default::default() };
        assert_eq!(explicitly(&t("Glass")), None);
        assert_eq!(explicitly(&Track { explicit: true, ..t("Glass") }), Some(true));
        // (Only not explicit, as a catalogue says of every song with nothing to clean.)
        assert_eq!(explicitly(&Track { clean: true, ..t("Billie Jean") }), None);
        for clean in ["Glass (Clean)", "Glass [Clean Version]", "Glass - Radio Edit", "Glass (Official Video) (Censored)"] {
            assert_eq!(explicitly(&t(clean)), Some(false), "{clean}");
        }
        for explicit in ["Glass (Explicit)", "Glass [Official Audio] [Explicit]", "Glass (Uncensored)"] {
            assert_eq!(explicitly(&t(explicit)), Some(true), "{explicit}");
        }
        // (Words of the song's own name say nothing.)
        for plain in ["Clean Up", "Dirty Glass", "Glass (Clean Bandit Remix)"] {
            assert_eq!(explicitly(&t(plain)), None, "{plain}");
        }
    }

    /// The likeliest are YouTube's first two others, not the one heard now.
    #[test]
    fn the_likeliest_versions_are_youtubes_first_two_others() {
        let v = |uri: &str, current: bool| Version { track: Track { uri: uri.into(), ..Default::default() }, place: Place::of(uri), current };
        let all = [v("youtube:aaaaaaaaaaa", true), v("spotify:track:1", false), v("youtube:bbbbbbbbbbb", false), v("soundcloud:5", false), v("youtube:ccccccccccc", false), v("youtube:ddddddddddd", false)];
        assert_eq!(likely(&all), ["bbbbbbbbbbb", "ccccccccccc"]);
    }

    #[test]
    fn records_keep_their_title_and_lose_editions_and_featured_artists() {
        assert_eq!(of(&record("Feel The Love", &["KIDS SEE GHOSTS", "Pusha T"])), want("Feel The Love", &["KIDS SEE GHOSTS", "Pusha T"], &[]));
        assert_eq!(release_of(&record("Feel The Love", &["KIDS SEE GHOSTS", "Pusha T"])).query(), "KIDS SEE GHOSTS Feel The Love");
        assert_eq!(of(&record("Feel The Love (feat. Pusha T)", &["KIDS SEE GHOSTS", "Pusha T"])), want("Feel The Love", &["KIDS SEE GHOSTS"], &["Pusha T"]));
        assert_eq!(of(&record("Here Comes The Sun - Remastered 2019", &["The Beatles"])).0, "Here Comes The Sun");
        assert_eq!(of(&record("(I Can't Get No) Satisfaction - Mono Version", &["The Rolling Stones"])).0, "(I Can't Get No) Satisfaction");
        assert_eq!(of(&record("Old Town Road (feat. Billy Ray Cyrus) - Remix", &["Lil Nas X", "Billy Ray Cyrus"])), want("Old Town Road (Remix)", &["Lil Nas X"], &["Billy Ray Cyrus"]));
        assert_eq!(of(&record("Love Story (Taylor's Version)", &["Taylor Swift"])).0, "Love Story (Taylor's Version)");
        assert_eq!(of(&record("Bohemian Rhapsody - Remastered 2011", &["Queen"])).0, "Bohemian Rhapsody");
        assert_eq!(of(&record("Blinding Lights", &["The Weeknd"])).0, "Blinding Lights");
        assert_eq!(of(&record("Mr. Brightside", &["The Killers"])).0, "Mr. Brightside");
        assert_eq!(of(&record("Ghost Town - Radio Edit", &["Kanye West"])).0, "Ghost Town");
        // One credit with commas in it is one artist.
        assert_eq!(of(&record("EARFQUAKE", &["Tyler, The Creator"])).1, ["Tyler, The Creator"]);
        // Credited as one string: "feat." there is featured.
        let t = Track { uri: "deezer:1".into(), name: "One Kiss".into(), artists: "Calvin Harris feat. Dua Lipa".into(), ..Default::default() };
        assert_eq!(of(&t), want("One Kiss", &["Calvin Harris"], &["Dua Lipa"]));
    }

    #[test]
    fn uploads_lose_what_the_upload_says_of_itself() {
        let cases: &[(&str, &str, &str, &[&str], &[&str])] = &[
            ("Kids See Ghosts - Feel The Love (feat. Pusha T) [Official Audio]", "KIDS SEE GHOSTS", "Feel The Love", &["Kids See Ghosts"], &["Pusha T"]),
            ("Rick Astley - Never Gonna Give You Up (Official Music Video)", "Rick Astley", "Never Gonna Give You Up", &["Rick Astley"], &[]),
            ("Never Gonna Give You Up", "Rick Astley - Topic", "Never Gonna Give You Up", &["Rick Astley"], &[]),
            ("Lucid Dreams", "JuiceWRLDVEVO", "Lucid Dreams", &["Juice WRLD"], &[]),
            ("Juice WRLD - Lucid Dreams (Directed by Cole Bennett)", "Lyrical Lemonade", "Lucid Dreams", &["Juice WRLD"], &[]),
            ("Blinding Lights - The Weeknd", "The Weeknd", "Blinding Lights", &["The Weeknd"], &[]),
            ("The Weeknd ft. Daft Punk - Starboy (Official Video)", "TheWeekndVEVO", "Starboy", &["The Weeknd"], &["Daft Punk"]),
            ("Drake – God's Plan [Lyrics]", "7clouds Rap", "God's Plan", &["Drake"], &[]),
            ("Daft Punk 'Get Lucky' (Official Audio) ft. Pharrell Williams, Nile Rodgers", "Daft Punk", "Get Lucky", &["Daft Punk"], &["Pharrell Williams", "Nile Rodgers"]),
            ("Billie Eilish - bad guy (Lyrics)", "Dan Music", "bad guy", &["Billie Eilish"], &[]),
            ("XXXTENTACION - SAD! (OFFICIAL MUSIC VIDEO)", "XXXTENTACION", "SAD!", &["XXXTENTACION"], &[]),
            ("Mark Ronson - Uptown Funk (Official Video) ft. Bruno Mars", "Mark Ronson", "Uptown Funk", &["Mark Ronson"], &["Bruno Mars"]),
            ("Avicii - Wake Me Up (Official Video) | HD", "AviciiOfficialVEVO", "Wake Me Up", &["Avicii"], &[]),
            ("Tame Impala - The Less I Know The Better (Live at Coachella)", "Coachella", "The Less I Know The Better (Live at Coachella)", &["Tame Impala"], &[]),
            ("Gotye - Somebody That I Used To Know (feat. Kimbra) - official music video", "gotyemusic", "Somebody That I Used To Know", &["Gotye"], &["Kimbra"]),
            ("Bad Bunny x Jhay Cortez - DÁKITI (Video Oficial)", "Bad Bunny", "DÁKITI", &["Bad Bunny", "Jhay Cortez"], &[]),
            ("Gorillaz - Feel Good Inc. (Official Video)", "Gorillaz", "Feel Good Inc.", &["Gorillaz"], &[]),
            ("Calvin Harris, Dua Lipa - One Kiss (Official Video)", "CalvinHarrisVEVO", "One Kiss", &["Calvin Harris, Dua Lipa"], &[]),
            ("Rich Flex (prod. by Tay Keith)", "Drake - Topic", "Rich Flex", &["Drake"], &[]),
            ("Kendrick Lamar - HUMBLE. (Explicit)", "KendrickLamarVEVO", "HUMBLE.", &["Kendrick Lamar"], &[]),
            ("M83 'Midnight City' Official video", "M83", "Midnight City", &["M83"], &[]),
            ("Coldplay - Viva La Vida (Official Video) [4K Remaster]", "Coldplay", "Viva La Vida", &["Coldplay"], &[]),
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official", "Bohemian Rhapsody", &["Queen"], &[]),
            ("Eminem - Lose Yourself [HD]", "msvogue23", "Lose Yourself", &["Eminem"], &[]),
            ("Earth, Wind & Fire - September (Official Video)", "Earth, Wind & Fire", "September", &["Earth, Wind & Fire"], &[]),
            ("【MV】YOASOBI「アイドル」Official Music Video", "Ayase / YOASOBI", "アイドル", &["YOASOBI"], &[]),
            ("Taylor Swift - Love Story (Taylor's Version) (Lyric Video)", "Taylor Swift", "Love Story (Taylor's Version)", &["Taylor Swift"], &[]),
            ("Daft Punk - One More Time (Official Video) 🎵✨", "Daft Punk", "One More Time", &["Daft Punk"], &[]),
            ("Fred again.. - Delilah (pull me out of this) [Official Audio]", "Fred again..", "Delilah", &["Fred again.."], &[]),
            ("Linkin Park - Numb [Official Music Video] [4K UPGRADE]", "Linkin Park", "Numb", &["Linkin Park"], &[]),
            ("Dua Lipa - Levitating Featuring DaBaby (Official Music Video)", "Dua Lipa", "Levitating", &["Dua Lipa"], &["DaBaby"]),
            ("ROSALÍA - DESPECHÁ (Official Video)", "ROSALÍA", "DESPECHÁ", &["ROSALÍA"], &[]),
            ("Bad Habit", "Steve Lacy", "Bad Habit", &["Steve Lacy"], &[]),
        ];
        for (name, channel, title, artists, featured) in cases {
            assert_eq!(of(&video(name, channel)), want(title, artists, featured), "{name} by {channel}");
        }
        // SoundCloud's the same way.
        let sc = Track { uri: "soundcloud:1".into(), name: "Flume - Never Be Like You feat. Kai".into(), artists: "Flume".into(), ..Default::default() };
        assert_eq!(of(&sc), want("Never Be Like You", &["Flume"], &["Kai"]));
        // An upload whose record is known: the record's.
        let known = Track { uploader: "Lyrical Lemonade".into(), ..record("Lucid Dreams", &["Juice WRLD"]) };
        assert_eq!(of(&Track { uri: "youtube:aaaaaaaaaaa".into(), ..known }).1, ["Juice WRLD"]);
        // A file with no tags, named as an upload is.
        let file = Track { uri: "local:1".into(), name: "Gorillaz - Clint Eastwood (Official Video)".into(), ..Default::default() };
        assert_eq!(of(&file), want("Clint Eastwood", &["Gorillaz"], &[]));
    }

    #[test]
    fn the_query_is_the_lead_artist_and_the_title() {
        assert_eq!(release_of(&video("Bad Bunny x Jhay Cortez - DÁKITI (Video Oficial)", "Bad Bunny")).query(), "Bad Bunny DÁKITI");
        assert_eq!(release_of(&video("Feel The Love", "")).query(), "Feel The Love");
    }

    fn v(uri: &str, secs: u32) -> Track {
        song(uri, "Vela", "Low Tide", secs)
    }

    #[test]
    fn the_current_version_leads_and_each_comes_once() {
        let own = v("spotify:track:own", 180);
        let songs = vec![v("deezer:1", 180), v("youtube:bbbbbbbbbbb", 183), v("deezer:1", 180)];
        let sounds = vec![v("soundcloud:9", 181)];
        let files = vec![v("local:5", 179)];
        // Heard from the YouTube upload: that one is current, and leads.
        let found = merge(&own, Some("bbbbbbbbbbb"), songs.clone(), sounds.clone(), files.clone(), true);
        let uris: Vec<&str> = found.iter().map(|v| v.track.uri.as_str()).collect();
        assert_eq!(uris, ["youtube:bbbbbbbbbbb", "deezer:1", "soundcloud:9", "local:5"]);
        assert!(found[0].current && found.iter().skip(1).all(|v| !v.current));
        assert_eq!(found.iter().map(|v| v.place).collect::<Vec<_>>(), [Place::YouTube, Place::Release, Place::SoundCloud, Place::Local]);
        // Not turned up by the search: the song itself stands for the current one.
        let found = merge(&own, None, songs.clone(), sounds.clone(), files.clone(), true);
        assert_eq!(found[0].track.uri, "spotify:track:own");
        assert!(found[0].current);
        // A SoundCloud upload chosen before is current by its uri.
        let found = merge(&own, Some("soundcloud:9"), songs, sounds, files, true);
        assert_eq!(found[0].track.uri, "soundcloud:9");
    }

    /// The record and the upload heard now both among the versions: the upload alone is
    /// current. Not among them, the song itself is.
    #[test]
    fn one_version_alone_is_current() {
        let own = v("deezer:1", 180);
        let songs = vec![v("deezer:1", 180), v("youtube:bbbbbbbbbbb", 181), v("youtube:ccccccccccc", 240)];
        let found = merge(&own, Some("bbbbbbbbbbb"), songs.clone(), Vec::new(), Vec::new(), true);
        assert_eq!(found[0].track.uri, "youtube:bbbbbbbbbbb");
        assert!(found[0].current && found.iter().skip(1).all(|v| !v.current));
        assert!(found.iter().any(|v| v.track.uri == "deezer:1"));
        assert_eq!(counts(&found), [1, 0, 0, 0, 1]);
        // Heard from an upload that isn't among them: the song itself, once.
        let found = merge(&own, Some("zzzzzzzzzzz"), songs.clone(), Vec::new(), Vec::new(), true);
        assert_eq!(found[0].track.uri, "deezer:1");
        assert!(found[0].current && found.iter().skip(1).all(|v| !v.current));
        assert_eq!(found.iter().filter(|v| v.track.uri == "deezer:1").count(), 1);
        let found = merge(&own, None, songs, Vec::new(), Vec::new(), true);
        assert!(found[0].track.uri == "deezer:1" && found.iter().filter(|v| v.current).count() == 1);
    }

    #[test]
    fn without_youtube_its_uploads_are_left_out() {
        let own = v("spotify:track:own", 180);
        let found = merge(&own, None, vec![v("youtube:bbbbbbbbbbb", 183), v("spotify:track:2", 180)], vec![v("soundcloud:9", 181)], Vec::new(), false);
        assert!(found.iter().all(|v| v.place != Place::YouTube));
        assert_eq!(found.len(), 3);
        // (The song heard now is still shown as such, even from YouTube: nothing is asked for it.)
        let upload = v("youtube:ccccccccccc", 180);
        let found = merge(&upload, Some("ccccccccccc"), vec![v("youtube:bbbbbbbbbbb", 183)], Vec::new(), Vec::new(), false);
        assert_eq!(found.iter().map(|v| v.track.uri.as_str()).collect::<Vec<_>>(), ["youtube:ccccccccccc"]);
    }

    #[test]
    fn while_youtube_limits_noobify_a_lookup_asks_nothing_of_it() {
        let _held = crate::limits::tests::lock();
        crate::limits::tests::hold(&crate::limits::YOUTUBE_MEDIA);
        let src = Arc::new(Canned {
            // (Another take of the song, as YouTube's search has it.)
            youtube: vec![song("youtube:bbbbbbbbbbb", "Vela", "Low Tide (Live)", 240)],
            soundcloud: vec![v("soundcloud:9", 181)],
            catalogue: vec![v("deezer:1", 180)],
            ..Default::default()
        });
        let own = record("Feel The Love", &["KIDS SEE GHOSTS", "Pusha T"]);
        let turned = crate::limits::tests::turned("YouTube");
        let found = look(src.clone(), &own, Some("KIDS SEE GHOSTS Feel The Love".into()), Vec::new);
        // (Not even turned away at the gate: it wasn't asked.)
        let turned = crate::limits::tests::turned("YouTube") - turned;
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let found = found.unwrap();
        assert!(src.asked_of("YouTube").is_empty());
        assert_eq!(turned, 0);
        assert!(found.youtube_left_out);
        assert_eq!(src.asked_of("catalogue"), ["KIDS SEE GHOSTS Feel The Love"]);
        assert_eq!(src.asked_of("SoundCloud"), ["KIDS SEE GHOSTS Feel The Love"]);
        assert_eq!(found.versions.iter().map(|v| v.track.uri.as_str()).collect::<Vec<_>>(), ["spotify:track:1", "deezer:1", "soundcloud:9"]);
        // Answering again, YouTube's are asked for and shown.
        let found = look(src.clone(), &own, Some("KIDS SEE GHOSTS Feel The Love".into()), Vec::new).unwrap();
        assert_eq!(src.asked_of("YouTube").len(), 1);
        assert!(!found.youtube_left_out && found.versions.iter().any(|v| v.place == Place::YouTube));
    }

    /// Among a song's versions, YouTube's uploads that are its record's own audio stay
    /// beside the record (the search shows the record once, those folded into it).
    #[test]
    fn the_versions_keep_the_uploads_that_are_the_record_itself() {
        let _held = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let record = song("deezer:124603270", "Drake, Wizkid, Kyla", "One Dance", 174);
        let src = Arc::new(Canned {
            catalogue: vec![record.clone()],
            youtube: vec![
                song("youtube:FOqKN-ouAUE", "Drake Media", "One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", 175),
                song("youtube:ki0Ocze98U8", "Billion Stars", "Drake - One Dance (Lyrics) ft. Wizkid & Kyla", 175),
                song("youtube:aaaaaaaaaaa", "Drake", "One Dance (Live On SNL)", 200),
            ],
            ..Default::default()
        });
        let (found, _) = crate::search::songs(src.clone(), "Drake One Dance", true).unwrap();
        assert_eq!(found.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["deezer:124603270", "youtube:aaaaaaaaaaa"]);
        let found = look(src, &record, None, Vec::new).unwrap();
        let uris: Vec<&str> = found.versions.iter().map(|v| v.track.uri.as_str()).collect();
        assert_eq!(uris[0], "deezer:124603270");
        for upload in ["youtube:FOqKN-ouAUE", "youtube:ki0Ocze98U8", "youtube:aaaaaaaaaaa"] {
            assert!(uris.contains(&upload), "{upload}: {uris:?}");
        }
    }

    #[test]
    fn files_answer_as_a_search_would() {
        let files = vec![song("local:1", "Kids See Ghosts", "Feel The Love", 165), song("local:2", "Kanye West", "Ghost Town", 271), song("local:3", "Kid Cudi", "Love", 200)];
        let found = files_for("KIDS SEE GHOSTS Feel The Love", files.clone());
        assert_eq!(found.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["local:1"]);
        assert!(files_for("", files).is_empty());
    }

    #[test]
    fn tabs_counts_and_the_order_by_length() {
        let own = v("spotify:track:own", 180);
        let list = merge(&own, None, vec![v("deezer:1", 200), v("youtube:bbbbbbbbbbb", 181), v("youtube:ccccccccccc", 240)], vec![v("soundcloud:9", 179)], Vec::new(), true);
        // (own, deezer:1, youtube b, youtube c, soundcloud 9)
        assert_eq!(counts(&list), [2, 0, 1, 0, 1]);
        assert_eq!(shown(&list, None, false, 180), [0, 1, 2, 3, 4]);
        assert_eq!(shown(&list, Some(Place::YouTube), false, 180), [0, 2, 3]);
        assert_eq!(shown(&list, None, true, 180), [0, 2, 4, 1, 3]);
        assert!(close_length(180, 183) && !close_length(180, 184) && !close_length(0, 0));
    }

    #[test]
    fn the_next_one_is_the_next_upload_not_heard_yet() {
        let own = v("spotify:track:own", 180);
        let list = merge(&own, Some("bbbbbbbbbbb"), vec![v("deezer:1", 200), v("youtube:bbbbbbbbbbb", 181), v("youtube:ccccccccccc", 240), v("youtube:ddddddddddd", 180)], vec![v("soundcloud:9", 179)], Vec::new(), true);
        // (youtube b current, deezer 1, youtube c, youtube d, soundcloud 9)
        let order: Vec<usize> = (0..list.len()).collect();
        assert_eq!(next_of(&list, &order, &["bbbbbbbbbbb".into()]), Some(2));
        assert_eq!(next_of(&list, &order, &["bbbbbbbbbbb".into(), "ccccccccccc".into()]), Some(3));
        let all: Vec<String> = ["bbbbbbbbbbb", "ccccccccccc", "ddddddddddd", "soundcloud:9"].map(String::from).to_vec();
        assert_eq!(next_of(&list, &order, &all), Some(2));
        // Records are never stepped to.
        let only_records = merge(&own, None, vec![v("deezer:1", 200)], Vec::new(), Vec::new(), true);
        assert_eq!(next_of(&only_records, &[0, 1], &[]), None);
    }

    #[test]
    fn the_field_takes_the_matched_record_until_it_is_typed_in() {
        let mut d = Dialog::new(video("Kids See Ghosts - Feel The Love (feat. Pusha T) [Official Audio]", "KIDS SEE GHOSTS"));
        assert_eq!(d.query, "Kids See Ghosts Feel The Love");
        d.answered(0, Ok(Found { query: "KIDS SEE GHOSTS Feel The Love".into(), ..Default::default() }));
        assert_eq!(d.query, "KIDS SEE GHOSTS Feel The Love");
        // An older lookup's answer is let go of; one typed in is kept.
        d.turn = 2;
        d.query = "feel the love live".into();
        d.answered(1, Ok(Found { query: "other".into(), ..Default::default() }));
        assert!(d.query == "feel the love live" && d.found.as_ref().is_some_and(|f| f.as_ref().unwrap().query != "other"));
        d.answered(2, Ok(Found { query: "feel the love live".into(), ..Default::default() }));
        assert_eq!(d.found.unwrap().unwrap().query, "feel the love live");
    }

    #[test]
    fn a_title_shown_short_of_room_loses_only_what_is_about_the_upload() {
        let table: &[(&str, &str)] = &[
            // Dropped: what only says what kind of upload it is.
            ("Kanye West - Dark Matter (Official Music Video)", "Kanye West - Dark Matter"),
            ("Rick Astley - Never Gonna Give You Up (Official Video)", "Rick Astley - Never Gonna Give You Up"),
            ("Kids See Ghosts - Freeee (Official Audio)", "Kids See Ghosts - Freeee"),
            ("Juice WRLD - Lucid Dreams (Lyrics)", "Juice WRLD - Lucid Dreams"),
            ("Daft Punk - Around the World [HQ]", "Daft Punk - Around the World"),
            ("Tame Impala - Borderline (Visualizer)", "Tame Impala - Borderline"),
            ("Billie Eilish - bad guy (Official Lyric Video)", "Billie Eilish - bad guy"),
            ("Linkin Park - Numb [Official Music Video] [4K UPGRADE]", "Linkin Park - Numb"),
            ("Bad Bunny - Tití Me Preguntó (Video Oficial)", "Bad Bunny - Tití Me Preguntó"),
            ("Avicii - Wake Me Up (Official Video) | HD", "Avicii - Wake Me Up"),
            ("Kendrick Lamar - Not Like Us | Trap Nation", "Kendrick Lamar - Not Like Us"),
            ("Song Name - Official Music Video", "Song Name"),
            ("M83 'Midnight City' Official video", "M83 'Midnight City'"),
            ("【MV】YOASOBI「アイドル」Official Music Video", "YOASOBI「アイドル」"),
            ("Daft Punk - One More Time (Official Video) 🎵✨", "Daft Punk - One More Time 🎵✨"),
            ("Mark Ronson - Uptown Funk (Official Video) ft. Bruno Mars", "Mark Ronson - Uptown Funk ft. Bruno Mars"),
            ("Song [M/V]", "Song"),
            ("Song (Official 4K Video)", "Song"),
            // Kept: whatever tells one take or edition from another, and anything not
            // wholly the upload's.
            ("Kids See Ghosts - Feel The Love (feat. Pusha T) [Official Audio]", "Kids See Ghosts - Feel The Love (feat. Pusha T)"),
            ("Old Town Road (Remix) (Official Video)", "Old Town Road (Remix)"),
            ("Nirvana - About a Girl (Live) [HD]", "Nirvana - About a Girl (Live)"),
            ("Song (Acoustic)", "Song (Acoustic)"),
            ("Song (Slowed + Reverb)", "Song (Slowed + Reverb)"),
            ("Song (Sped Up) [Official Audio]", "Song (Sped Up)"),
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen – Bohemian Rhapsody (Official Video Remastered)"),
            ("Coldplay - Viva La Vida (Official Video) [4K Remaster]", "Coldplay - Viva La Vida [4K Remaster]"),
            ("Here Comes The Sun (Remastered 2019)", "Here Comes The Sun (Remastered 2019)"),
            ("Bohemian Rhapsody - Remastered 2011", "Bohemian Rhapsody - Remastered 2011"),
            ("Song (Explicit) [Official Video]", "Song (Explicit)"),
            ("Love Story (Taylor's Version)", "Love Story (Taylor's Version)"),
            ("(I Can't Get No) Satisfaction (Official Lyric Video)", "(I Can't Get No) Satisfaction"),
            ("Fred again.. - Delilah (pull me out of this) (Official Music Video)", "Fred again.. - Delilah (pull me out of this)"),
            ("Billie Eilish - Ocean Eyes | A COLORS SHOW", "Billie Eilish - Ocean Eyes | A COLORS SHOW"),
            ("Mac Miller - Small Worlds | NPR Music Tiny Desk Concert", "Mac Miller - Small Worlds | NPR Music Tiny Desk Concert"),
            ("Song | Live at Wembley | HD", "Song | Live at Wembley"),
            ("Song (Radio Edit)", "Song (Radio Edit)"),
            ("Song (Music)", "Song (Music)"),
            ("Video Killed the Radio Star", "Video Killed the Radio Star"),
            ("India.Arie - Video", "India.Arie - Video"),
            ("Charli XCX - Official", "Charli XCX - Official"),
            ("Lyrics", "Lyrics"),
            ("Song (Official Video", "Song"),
            ("Song (Live", "Song (Live"),
            ("Sigur Rós - Hoppípolla", "Sigur Rós - Hoppípolla"),
            ("BTS (방탄소년단) 'Dynamite' Official MV", "BTS (방탄소년단) 'Dynamite'"),
            // Nothing but the upload's words: given back whole, not emptied.
            ("(Official Music Video)", "(Official Music Video)"),
            ("[HQ] [Official Audio]", "[HQ] [Official Audio]"),
            ("", ""),
        ];
        for (title, shown) in table {
            assert_eq!(without_upload_noise(title), *shown, "{title}");
        }
    }

    /// Two windows for the same song, however its words were written, ask everyone once,
    /// even at the same moment; and again only once the answer is old, or was none.
    #[test]
    fn a_song_looked_for_twice_is_asked_for_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        assert_eq!(norm_words("Imogen Heap - Headlock"), norm_words("  imogen heap  headlock "));
        assert_ne!(norm_words("Imogen Heap Headlock"), norm_words("Imogen Heap Hide"));
        let (looks, asked) = (Looks::new(std::time::Duration::from_secs(600)), AtomicUsize::new(0));
        let ask = |looks: &Looks, words: &str, youtube: bool| {
            looks.look((norm_words(words), youtube), || {
                asked.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(60));
                Ok(Looked { songs: vec![Track { uri: "youtube:look0000001".into(), ..Default::default() }], sounds: Vec::new() })
            })
        };
        std::thread::scope(|s| {
            for words in ["Imogen Heap - Headlock", "imogen heap headlock", "Imogen Heap  Headlock"] {
                let (looks, ask) = (&looks, &ask);
                s.spawn(move || assert_eq!(ask(looks, words, true).unwrap().songs.len(), 1));
            }
        });
        assert_eq!(asked.load(Ordering::SeqCst), 1, "asked beside the one being asked");
        // With YouTube left out it is another question.
        ask(&looks, "imogen heap headlock", false).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // Old, it is asked again; and what failed or found nothing isn't an answer.
        let short = Looks::new(std::time::Duration::ZERO);
        ask(&short, "a", true).unwrap();
        ask(&short, "a", true).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 4);
        assert!(looks.look(("b".into(), true), || Err("offline".into())).is_err());
        assert!(looks.look(("b".into(), true), || Ok(Looked::default())).unwrap().songs.is_empty());
        ask(&looks, "b", true).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 5);
    }

    /// "Choose a version" opened, closed and opened again: everyone is asked once.
    #[test]
    fn a_window_opened_again_asks_nobody_again() {
        let _held = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let src = Arc::new(Canned { youtube: vec![song("youtube:bbbbbbbbbbb", "Vela", "Harbour Twice (Live)", 240)], soundcloud: vec![v("soundcloud:9", 181)], catalogue: vec![v("deezer:1", 180)], ..Default::default() });
        let own = record("Harbour Twice", &["Vela"]);
        let first = look(src.clone(), &own, Some("Vela Harbour Twice".into()), Vec::new).unwrap();
        let again = look(src.clone(), &own, Some("vela  harbour twice".into()), Vec::new).unwrap();
        let uris = |f: &Found| f.versions.iter().map(|v| v.track.uri.clone()).collect::<Vec<_>>();
        assert_eq!(uris(&first), uris(&again));
        assert_eq!((src.asked_of("YouTube").len(), src.asked_of("SoundCloud").len(), src.asked_of("catalogue").len()), (1, 1, 1));
    }
}
