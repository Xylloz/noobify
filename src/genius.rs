//! Genius (genius.com): a song's words, when no other source has them (see
//! `lyrics::find`), and its notes, the annotations listeners have written on lines of
//! it, shown on Now Playing's lyrics (Settings → Lyric notes). Notes are asked for only
//! once the words are on screen, in the background, so they never hold the words up;
//! kept on disk once found, and never asked while offline or for a while after Genius
//! asks to be left be (429). Named only as noobify.

use crate::lyrics::{norm, Line};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One note: the words of the song it is on, what it says, and where it is on Genius.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub fragment: String,
    pub body: String,
    pub url: String,
}

/// Whether Genius is used at all in this build. Off for 0.5.5 (its words and its notes
/// come back in 0.6.0's beta): nothing here is asked of Genius, no note is shown, and
/// Settings has no row for them. The setting saved (`Config::genius_notes`) is kept
/// as it is.
pub(crate) const ENABLED: bool = false;

/// Whether notes are shown (Settings → Lyric notes), as `config` has it, read once.
static ON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);

/// Whether Genius's notes are shown on the lyrics, and asked for.
pub fn on() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    ENABLED
        && match ON.load(Relaxed) {
            u8::MAX => {
                let on = crate::config::load().genius_notes;
                ON.store(on as u8, Relaxed);
                on
            }
            n => n == 1,
        }
}

/// Notes shown or not, from now on (the setting is saved by the caller).
pub fn set_on(on: bool) {
    ON.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Until when Genius is not asked anything: after it turned a question down or
/// couldn't be reached, for `REST`.
static HELD: Mutex<Option<Instant>> = Mutex::new(None);
const REST: Duration = Duration::from_secs(10 * 60);

/// One answer of Genius's: Err when it couldn't be asked, refused (429 and the like:
/// it is then left be a while) or didn't answer in JSON.
fn ask(url: &str) -> Result<Value, ()> {
    // (Offline, or the network kept out: not asked, and not held off for it either,
    // so notes come as soon as it's back.)
    // (Nor at all while Genius isn't used: see `ENABLED`.)
    if !ENABLED || cfg!(test) || !crate::net::up() || crate::net::sealed() || crate::lock(&HELD).is_some_and(|until| Instant::now() < until) {
        return Err(());
    }
    crate::trace(&format!("genius: {url}"));
    match crate::http::get(url).header("User-Agent", crate::http::USER_AGENT).call() {
        Ok(mut r) => r.body_mut().read_json().map_err(|_| ()),
        Err(ureq::Error::StatusCode(404)) => Err(()),
        Err(_) => {
            *crate::lock(&HELD) = Some(Instant::now() + REST);
            Err(())
        }
    }
}

/// A page of Genius's, as text.
fn page(url: &str) -> Option<String> {
    if !ENABLED || cfg!(test) || !url.starts_with("https://genius.com/") || crate::lock(&HELD).is_some_and(|until| Instant::now() < until) {
        return None;
    }
    match crate::http::get(url).header("User-Agent", crate::http::USER_AGENT).call() {
        Ok(mut r) => r.body_mut().with_config().limit(4 << 20).read_to_string().ok(),
        Err(_) => {
            *crate::lock(&HELD) = Some(Instant::now() + REST);
            None
        }
    }
}

/// The songs in a search answer, as (id, title, artist, page).
pub(crate) fn hits(v: &Value) -> Vec<(u64, String, String, String)> {
    let sections = v["response"]["sections"].as_array().into_iter().flatten().flat_map(|s| s["hits"].as_array().into_iter().flatten());
    let flat = v["response"]["hits"].as_array().into_iter().flatten();
    sections
        .chain(flat)
        .filter_map(|h| {
            let r = &h["result"];
            Some((r["id"].as_u64()?, r["title"].as_str()?.to_owned(), r["primary_artist"]["name"].as_str().or(r["artist_names"].as_str()).unwrap_or_default().to_owned(), r["url"].as_str()?.to_owned()))
        })
        .collect()
}

/// The song of `artist` called `title` on Genius, as (id, page): the same title (or
/// one within the other, long enough to say so) by the same artist.
fn song(artist: &str, title: &str) -> Result<Option<(u64, String)>, ()> {
    let v = ask(&format!("https://genius.com/api/search/song?per_page=5&q={}", crate::http::encode(&format!("{artist} {title}"))))?;
    Ok(best(&hits(&v), artist, title))
}

/// The hit of `found` that is `artist`'s `title`.
pub(crate) fn best(found: &[(u64, String, String, String)], artist: &str, title: &str) -> Option<(u64, String)> {
    let (na, nt) = (norm(artist), norm(title));
    found
        .iter()
        .find(|(_, t, a, _)| {
            let (ct, ca) = (norm(t), norm(a));
            let title_ok = ct == nt || (ct.chars().count().min(nt.chars().count()) >= 5 && (ct.contains(&nt) || nt.contains(&ct)));
            title_ok && !ca.is_empty() && !na.is_empty() && (ca.contains(&na) || na.contains(&ca))
        })
        .map(|(id, _, _, url)| (*id, url.clone()))
}

/// The words of `artist`'s `title` on Genius, without times (Genius has none).
pub fn lyrics(artist: &str, title: &str) -> Option<Vec<Line>> {
    let (_, url) = song(artist, title).ok()??;
    let lines = words_of(&page(&url)?);
    (lines.len() >= 4).then(|| lines.into_iter().map(|l| (None, l)).collect())
}

/// Text of HTML: tags dropped, the common entities read.
fn text_of(html: &str) -> String {
    let (mut out, mut tag) = (String::new(), false);
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
}

/// The words on a Genius song page, a line each: what its lyrics containers hold,
/// without the headings over them ("[Chorus]") or what is marked as not the words.
pub(crate) fn words_of(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("data-lyrics-container=\"true\"") {
        let after = &rest[at..];
        let Some(open_end) = after.find('>') else { break };
        let body = &after[open_end + 1..];
        // The container's own end: its <div>s and </div>s counted.
        let (mut depth, mut i, mut end) = (1usize, 0usize, body.len());
        let mut kept = String::new();
        let mut skip_from: Option<usize> = None;
        while i < body.len() {
            let here = &body[i..];
            if here.starts_with("<div") {
                if skip_from.is_none() && here[..here.find('>').unwrap_or(here.len())].contains("data-exclude-from-selection") {
                    skip_from = Some(depth);
                }
                depth += 1;
            } else if here.starts_with("</div") {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
                if skip_from == Some(depth) {
                    skip_from = None;
                    i += here.find('>').map_or(here.len(), |e| e + 1);
                    continue;
                }
            }
            if here.starts_with("<br") {
                if skip_from.is_none() {
                    kept.push('\n');
                }
                i += here.find('>').map_or(here.len(), |e| e + 1);
                continue;
            }
            let c = here.chars().next().unwrap_or(' ');
            if skip_from.is_none() {
                kept.push(c);
            }
            i += c.len_utf8();
        }
        for line in text_of(&kept).lines() {
            let line = line.trim();
            if !line.is_empty() && !(line.starts_with('[') && line.ends_with(']')) {
                out.push(line.to_owned());
            }
        }
        rest = &body[end.min(body.len())..];
    }
    out
}

/// The notes in a referents answer, those with something to say.
pub(crate) fn notes_of(v: &Value) -> Vec<Note> {
    v["response"]["referents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let note = r["annotations"].as_array()?.first()?;
            let body = note["body"]["plain"].as_str()?.trim().to_owned();
            let fragment = r["fragment"].as_str()?.trim().to_owned();
            let url = genius_link(note["share_url"].as_str().or(r["url"].as_str()));
            (!body.is_empty() && !fragment.is_empty()).then_some(Note { fragment, body, url })
        })
        .collect()
}

/// A note's link, when it is Genius's own; Genius's home page otherwise (it is shown
/// and opened as Genius's).
fn genius_link(url: Option<&str>) -> String {
    url.filter(|u| u.starts_with("https://genius.com/") && !u.chars().any(char::is_whitespace)).unwrap_or("https://genius.com").to_owned()
}

/// Where `artist`'s `title`'s notes are kept.
fn kept_file(artist: &str, title: &str) -> std::path::PathBuf {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("{}\n{}", norm(artist), norm(title)).as_bytes());
    let name: String = hash.iter().take(10).map(|b| format!("{b:02x}")).collect();
    crate::config::dir().join("genius").join(format!("{name}.json"))
}

/// The notes on `artist`'s `title`: kept ones (a week, when there were none), else
/// asked of Genius. Err when they couldn't be had (offline, refused): nothing is kept,
/// and nothing shows.
pub fn notes(artist: &str, title: &str) -> Result<Vec<Note>, ()> {
    let file = kept_file(artist, title);
    if let Some((when, notes)) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<(u64, Vec<Note>)>(&b).ok())
        && (!notes.is_empty() || crate::now_secs() < when + 7 * 86_400)
    {
        return Ok(notes);
    }
    let notes = match song(artist, title)? {
        Some((id, _)) => notes_of(&ask(&format!("https://genius.com/api/referents?song_id={id}&text_format=plain&per_page=50"))?),
        None => Vec::new(),
    };
    if let Ok(json) = serde_json::to_vec(&(crate::now_secs(), &notes)) {
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        let _ = crate::config::save(&file, json);
    }
    Ok(notes)
}

/// For each of `lines`, the note on it, if any: a note is on every line its words
/// are part of, or that are part of its words (folded: see `fold`), long enough to
/// tell (eight letters).
pub fn on_lines(lines: &[Line], notes: &[Note]) -> Vec<Option<usize>> {
    let squash = |s: &str| crate::fold::plain(s);
    let parts: Vec<Vec<String>> = notes.iter().map(|n| n.fragment.lines().map(squash).filter(|p| p.chars().count() >= 8).collect()).collect();
    lines
        .iter()
        .map(|(_, text)| {
            let line = squash(text);
            if line.chars().count() < 8 {
                return None;
            }
            parts.iter().position(|ps| ps.iter().any(|p| line.contains(p.as_str()) || p.contains(line.as_str())))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note's link is Genius's own or Genius's home page: never another site's, nor
    /// a scheme of its own.
    #[test]
    fn a_note_links_only_to_genius() {
        assert_eq!(genius_link(Some("https://genius.com/12345/Artist-song/Line")), "https://genius.com/12345/Artist-song/Line");
        for odd in [Some("https://evil.example/genius.com/"), Some("javascript:alert(1)"), Some("file:///c:/x"), Some("https://genius.com.evil.example/"), Some("https://genius.com/a b"), None] {
            assert_eq!(genius_link(odd), "https://genius.com", "{odd:?}");
        }
        let v = serde_json::json!({"response": {"referents": [{"fragment": "a line long enough", "url": "https://elsewhere.example/", "annotations": [{"body": {"plain": "A note."}}]}]}});
        assert_eq!(notes_of(&v)[0].url, "https://genius.com");
    }

    #[test]
    fn a_song_page_s_words_come_without_headings_or_the_page_s_own_text() {
        let html = r#"<html><div data-lyrics-container="true" class="x"><div data-exclude-from-selection="true"><span>12 Contributors</span><div>Translations</div></div>[Verse 1]<br/>I walk the <a href="/x"><span>line</span></a> tonight<br/>Don&#x27;t you &amp; me<br><br>[Chorus]<br>Over the moon</div><p>footer</p><div data-lyrics-container="true">Last <i>line</i> here</div></html>"#;
        assert_eq!(words_of(html), ["I walk the line tonight", "Don't you & me", "Over the moon", "Last line here"]);
    }

    #[test]
    fn notes_land_on_the_lines_they_are_about() {
        let v = serde_json::json!({"response": {"referents": [
            {"fragment": "I walk the line tonight\nDon't you and me", "url": "https://genius.com/1/x", "annotations": [{"body": {"plain": "About walking."}, "share_url": "https://genius.com/1"}]},
            {"fragment": "Óver the moon", "annotations": [{"body": {"plain": "  "}}]},
            {"fragment": "Last line here", "annotations": [{"body": {"plain": "The end."}}]}
        ]}});
        let notes = notes_of(&v);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].url, "https://genius.com/1");
        assert_eq!(notes[1].url, "https://genius.com");
        let lines: Vec<Line> = ["I walk the line tonight", "Don't you and me", "Over the moon", "Last line here", "oh"].iter().map(|l| (Some(0), l.to_string())).collect();
        assert_eq!(on_lines(&lines, &notes), [Some(0), Some(0), None, Some(1), None]);
    }

    #[test]
    fn the_hit_is_the_artist_s_song() {
        let v = serde_json::json!({"response": {"sections": [{"type": "song", "hits": [
            {"result": {"id": 7, "title": "Idol (Cover)", "primary_artist": {"name": "Someone"}, "url": "https://genius.com/a"}},
            {"result": {"id": 9, "title": "アイドル", "primary_artist": {"name": "YOASOBI"}, "url": "https://genius.com/b"}}
        ]}]}});
        let found = hits(&v);
        assert_eq!(best(&found, "YOASOBI", "アイドル"), Some((9, "https://genius.com/b".to_owned())));
        assert_eq!(best(&found, "YOASOBI", "Gunjou"), None);
        // In a test run Genius isn't asked.
        assert!(notes("YOASOBI", "never asked in a test").is_err());
    }
}
