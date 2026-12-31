//! What is only read of YouTube, straight from its own web service: a channel's page and
//! a playlist's songs. Quicker than starting yt-dlp for them (half a second, not three),
//! and under the gate for reading (`limits::YOUTUBE_BROWSE`), which the player's bot
//! check doesn't close: a channel still opens and a playlist's link still pastes while
//! no song can be fetched. yt-dlp's flat listing is what is left when YouTube's own
//! answer can't be read.

use super::*;

/// A channel's Videos tab, newest first, as `browse` is asked for it.
const VIDEOS_TAB: &str = "EgZ2aWRlb3PyBgQKAjoA";
/// The most pages of a playlist read here (a hundred songs each).
const PAGES: usize = 60;

/// Whether YouTube lets itself be read again: whose a well-known handle is, its smallest
/// question.
pub(crate) fn probe(pass: &crate::limits::Pass) -> crate::limits::Probe {
    use crate::limits::Probe;
    if cfg!(test) || crate::net::sealed() {
        return Probe::NoAnswer;
    }
    asked("probe");
    let body = serde_json::json!({ "url": "https://www.youtube.com/@YouTube", "context": web_client() });
    let answer = ask_youtube(pass, &api_address("navigation/resolve_url"), Some(&body), 8);
    match answer {
        Some(v) if v["endpoint"].is_object() => Probe::Back,
        _ if pass.was_refused() => Probe::Refused(None),
        _ => Probe::NoAnswer,
    }
}

/// What an answer's own alert says when it lists nothing ("This channel does not exist.").
fn alert(v: &Value) -> Option<String> {
    let mut alerts = Vec::new();
    find(v, "alertRenderer", &mut alerts);
    let a = alerts.into_iter().find(|a| a["type"].as_str() == Some("ERROR"))?;
    Some(a["text"]["simpleText"].as_str().or_else(|| a["text"]["runs"][0]["text"].as_str()).unwrap_or_default().to_owned())
}

/// One upload from YouTube's newer lists: its length is 0 when the list gives none (it is
/// live, or not out yet).
pub(super) fn lockup(l: &Value) -> Option<Track> {
    let id = l["contentId"].as_str().filter(|id| id.len() == 11)?;
    let mut badges = Vec::new();
    find(l, "thumbnailBadgeViewModel", &mut badges);
    let length = badges.iter().filter_map(|b| b["text"].as_str()).find(|t| t.contains(':')).unwrap_or_default();
    let mut by = Vec::new();
    find(&l["metadata"]["lockupMetadataViewModel"]["metadata"]["contentMetadataViewModel"]["metadataRows"][0], "browseId", &mut by);
    let channel = by.first().and_then(|id| id.as_str()).filter(|id| id.starts_with("UC")).and_then(|id| ChannelLink::of(&format!("https://www.youtube.com/channel/{id}")));
    Some(Track {
        uri: format!("youtube:{id}"),
        name: l["metadata"]["lockupMetadataViewModel"]["title"]["content"].as_str()?.to_owned(),
        // (A row that names no one starts with when it was put up, or how often it was seen.)
        artists: if channel.is_some() { lockup_text(l, 0, 0).trim_end_matches(" - Topic").to_owned() } else { String::new() },
        channel: channel.map(|c| c.to_string()).unwrap_or_default(),
        album: "YouTube".into(),
        art: thumb(id),
        art_big: thumb(id),
        duration_ms: (clock_secs(length).unwrap_or(0.0) as u32).saturating_mul(1000),
        ..Default::default()
    })
}

/// The uploads in one page of a list, in either of the shapes YouTube sends them.
fn uploads(rows: &[Value]) -> Vec<Track> {
    rows.iter()
        .filter_map(|row| {
            let (mut new, mut old) = (Vec::new(), Vec::new());
            find(row, "lockupViewModel", &mut new);
            find(row, "playlistVideoRenderer", &mut old);
            new.first().and_then(|l| lockup(l)).or_else(|| old.first().and_then(|v| listed(v, "shortBylineText")))
        })
        .collect()
}

/// The page after these rows, by the row they end with.
fn more(rows: &[Value]) -> Option<String> {
    let last = rows.last()?;
    let mut found = Vec::new();
    for key in ["continuationItemViewModel", "continuationItemRenderer"] {
        find(last, key, &mut found);
    }
    let mut tokens = Vec::new();
    find(found.first()?, "token", &mut tokens);
    tokens.first()?.as_str().map(str::to_owned)
}

/// The rows of the list itself, on its first page (a section after it is what YouTube
/// recommends, with a next page of its own) or on a later one.
fn rows(v: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    for key in ["continuationItems", "playlistVideoListRenderer", "itemSectionRenderer"] {
        find(v, key, &mut found);
        if let Some(first) = found.first() {
            return first.as_array().or_else(|| first["contents"].as_array()).cloned().unwrap_or_default();
        }
    }
    Vec::new()
}

/// The words of a page's heading, part by part ("762K subscribers", "182 videos").
fn heading(v: &Value) -> Vec<String> {
    let mut parts = Vec::new();
    find(&v["header"], "metadataParts", &mut parts);
    parts.into_iter().flat_map(|p| p.as_array().into_iter().flatten()).filter_map(|p| p["text"]["content"].as_str().or_else(|| p["avatarStack"]["avatarStackViewModel"]["text"]["content"].as_str())).map(str::to_owned).collect()
}

/// The figure a heading gives for `of` ("subscriber", "video").
fn figure(v: &Value, of: &str) -> Option<u64> {
    heading(v).iter().find(|part| part.split_whitespace().nth(1).is_some_and(|w| w.trim_end_matches('s') == of)).and_then(|part| count(part))
}

/// The playlist a link is of, when `browse` can list it. (A mix, `RD…`, is made up as it
/// is watched: it has no page of its own.)
/// Only of a link that is YouTube's: another site's, or SoundCloud's, can say `list=` too.
fn playlist_id(url: &str) -> Option<String> {
    if !is_link(url) || is_sound_link(url) {
        return None;
    }
    let uri = url.parse::<::http::Uri>().ok()?;
    let id = uri.query()?.split('&').find_map(|kv| kv.strip_prefix("list="))?;
    let whole = id.len() >= 12 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    (whole && ["PL", "OLAK5uy", "UU", "FL"].iter().any(|kind| id.starts_with(kind))).then(|| id.to_owned())
}

/// All of the playlist `url` is of. None when it can't be told from here (YouTube gave
/// no answer to one of its pages, or one that can't be read): it is then listed by
/// yt-dlp, never shown short.
pub(super) fn playlist(url: &str) -> Option<Result<Lookup, String>> {
    let id = playlist_id(url)?;
    let first = direct("browse", serde_json::json!({ "browseId": format!("VL{id}") }))?;
    if let Some(why) = alert(&first) {
        crate::trace(&format!("playlist: {why}"));
        return Some(Err("This playlist is empty, or private".into()));
    }
    let mut page = rows(&first);
    let mut tracks = uploads(&page);
    if tracks.is_empty() {
        return None;
    }
    let mut pages = 1;
    while let Some(token) = more(&page) {
        if pages == PAGES {
            return None;
        }
        page = rows(&direct("browse", serde_json::json!({ "continuation": token }))?);
        let next = uploads(&page);
        if next.is_empty() {
            return None;
        }
        tracks.extend(next);
        pages += 1;
    }
    // (YouTube leaves out by itself the videos that are gone; its heading counts them.)
    let left_out = figure(&first, "video").map_or(0, |all| (all as usize).saturating_sub(tracks.len()));
    let by = heading(&first).into_iter().find_map(|part| part.strip_prefix("by ").map(str::to_owned)).unwrap_or_default();
    let title = [&first["header"]["pageHeaderRenderer"]["pageTitle"], &first["metadata"]["playlistMetadataRenderer"]["title"]].iter().find_map(|t| t.as_str()).unwrap_or("Playlist").to_owned();
    let art = tracks.first().and_then(|t| t.art.clone());
    Some(Ok(Lookup { title, sub: left_out_said(by, left_out), art, tracks, single: false }))
}

/// Whose a channel's link is, by the id that never changes: said by the link, or asked
/// for a handle's. `Ok(None)` when YouTube gave no answer.
fn channel_id(link: &str) -> Result<Option<String>, String> {
    if let Some(id) = link.strip_prefix("https://www.youtube.com/channel/") {
        return if is_channel_id(id) { Ok(Some(id.to_owned())) } else { Err(CHANNEL_GONE.to_owned()) };
    }
    let Some(v) = direct("navigation/resolve_url", serde_json::json!({ "url": link })) else { return Ok(None) };
    if v["error"]["code"].as_u64() == Some(404) {
        return Err(CHANNEL_GONE.to_owned());
    }
    Ok(v["endpoint"]["browseEndpoint"]["browseId"].as_str().filter(|id| is_channel_id(id)).map(str::to_owned))
}

/// A channel's page from its Videos tab, as `browse` answers it.
fn channel_read(v: &Value, id: &str) -> Channel {
    let about = &v["metadata"]["channelMetadataRenderer"];
    let name = about["title"].as_str().or_else(|| v["header"]["pageHeaderRenderer"]["pageTitle"].as_str()).unwrap_or_default().to_owned();
    let link = format!("https://www.youtube.com/channel/{id}");
    let widest = |all: &Value| all.as_array().into_iter().flatten().max_by_key(|t| t["width"].as_u64()).and_then(|t| t["url"].as_str()).map(str::to_owned);
    let mut banners = Vec::new();
    find(&v["header"], "imageBannerViewModel", &mut banners);
    // (The smallest that is still sharp across a page, as `channel_listing` takes it.)
    let banner = banners.first().and_then(|b| b["image"]["sources"].as_array()).and_then(|all| all.iter().filter(|t| t["width"].as_u64().is_some_and(|w| w >= 1000)).min_by_key(|t| t["width"].as_u64())).and_then(|t| t["url"].as_str()).map(str::to_owned);
    let mut found = Vec::new();
    find(&v["contents"], "lockupViewModel", &mut found);
    let mut old = Vec::new();
    find(&v["contents"], "videoRenderer", &mut old);
    let tracks = found
        .into_iter()
        // (What only its members may play isn't for noobify, which is nobody's.)
        .filter(|l| {
            let mut badges = Vec::new();
            find(l, "badgeViewModel", &mut badges);
            !badges.iter().any(|b| b["iconName"].as_str() == Some("SPONSORSHIP_STAR"))
        })
        .filter_map(lockup)
        .chain(old.into_iter().filter_map(|v| listed(v, "ownerText")))
        .filter(|t| t.duration_ms > 0)
        .take(CHANNEL_SONGS)
        .map(|t| Track { artists: name.trim_end_matches(" - Topic").to_owned(), channel: link.clone(), ..t })
        .collect();
    Channel { name, link, art: widest(&about["avatar"]["thumbnails"]), banner, followers: figure(v, "subscriber"), tracks }
}

/// What is between `<tag>` and `</tag>`, the first time.
fn between<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let from = text.find(&format!("<{tag}>"))? + tag.len() + 2;
    let len = text[from..].find(&format!("</{tag}>"))?;
    Some(text[from..from + len].trim())
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// A channel from its feed, its last fifteen uploads: who it is and what they are called,
/// with no pictures of the channel and no lengths.
fn feed_read(feed: &str, id: &str) -> Option<Channel> {
    let link = format!("https://www.youtube.com/channel/{id}");
    let mut parts = feed.split("<entry>");
    let name = unescaped(between(parts.next()?, "title")?);
    let tracks = parts
        .filter_map(|e| {
            let id = between(e, "yt:videoId").filter(|id| id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))?;
            Some(Track { uri: format!("youtube:{id}"), name: unescaped(between(e, "title")?), artists: name.trim_end_matches(" - Topic").to_owned(), channel: link.clone(), album: "YouTube".into(), art: thumb(id), art_big: thumb(id), ..Default::default() })
        })
        .collect();
    Some(Channel { name, link, tracks, ..Default::default() })
}

/// A channel's page: its Videos tab, else its feed, else as yt-dlp lists it. (Once YouTube
/// refuses, the gate they all go through turns the rest away, and the last says why.)
pub(super) fn channel(link: &str) -> Result<Channel, String> {
    let mut bare = None;
    if let Some(id) = channel_id(link)? {
        if let Some(v) = direct("browse", serde_json::json!({ "browseId": id, "params": VIDEOS_TAB })) {
            if let Some(why) = alert(&v) {
                return Err(channel_failure(&why));
            }
            let read = channel_read(&v, &id);
            if !read.tracks.is_empty() {
                return Ok(read);
            }
            bare = Some(read).filter(|c| !c.name.is_empty());
        }
        if let Some(read) = direct_feed(&id).and_then(|feed| feed_read(&feed, &id)) {
            // (What the page itself said of the channel, with what the feed lists.)
            let read = match bare {
                Some(page) => Channel { tracks: read.tracks, ..page },
                None => read,
            };
            return Ok(read);
        }
    }
    dump("search", &["--playlist-end", &CHANNEL_SONGS.to_string()], &format!("{link}/videos")).map(|v| channel_listing(&v, link))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{YOUTUBE_BROWSE, YOUTUBE_MEDIA, tests as gates};

    const TAPES: &str = "https://www.youtube.com/channel/UCdemoLowTideTapes000001";
    const QUIET: &str = "https://www.youtube.com/playlist?list=PLdemoQuietHours01";

    fn kept(what: &str) -> Option<Value> {
        Some(serde_json::from_str::<Value>(include_str!("../fixtures/youtube-browse.json")).unwrap()[what].clone())
    }

    /// YouTube's own answers, by what is asked (as recorded, with made-up names).
    fn answered(url: &str, body: Option<&Value>) -> Option<Value> {
        let said = body.map(|b| b.to_string()).unwrap_or_default();
        match () {
            _ if url.contains("/feeds/") => kept("feed"),
            _ if said.contains("/@nobody") => Some(serde_json::json!({ "error": { "code": 404 } })),
            _ if url.contains("resolve_url") => kept("resolved"),
            _ if said.contains("demo-page-2") => kept("list_more"),
            _ if said.contains("VLPLdemoQuietHours01") => kept("list"),
            _ if said.contains("UCdemoLowTideTapes000001") => kept("videos"),
            _ => kept("gone"),
        }
    }

    /// Runs `f` with YouTube's lists answered by `with`, and its player refusing songs.
    fn refused_songs<R>(with: fn(&str, Option<&Value>) -> Option<Value>, f: impl FnOnce() -> R) -> R {
        let _lock = gates::lock();
        crate::store::test_profile();
        gates::open(&YOUTUBE_BROWSE);
        gates::hold(&YOUTUBE_MEDIA);
        *ANSWERS.lock().unwrap() = Some(with);
        let got = crate::limits::with_tag(crate::limits::Tag { run: 7, ..crate::limits::tag() }, f);
        *ANSWERS.lock().unwrap() = None;
        gates::open(&YOUTUBE_MEDIA);
        gates::open(&YOUTUBE_BROWSE);
        got
    }

    /// The case this is for: YouTube's player asks for a sign-in, so no song can be
    /// fetched, and a channel still opens with everything on its page.
    #[test]
    fn a_channel_opens_while_youtube_refuses_songs() {
        let page = refused_songs(answered, || {
            assert!(YOUTUBE_MEDIA.limited() && refused());
            channel_page(TAPES)
        })
        .unwrap();
        assert_eq!((page.name.as_str(), page.link.as_str(), page.followers), ("Low Tide Tapes", TAPES, Some(762_000)));
        // Its uploads with a length: not what is live now, nor what is its members' alone.
        assert_eq!(page.tracks.iter().map(|t| (t.uri.as_str(), t.duration_ms)).collect::<Vec<_>>(), [("youtube:tapesVid002", 555_000), ("youtube:tapesVid003", 221_000)]);
        assert!(page.tracks.iter().all(|t| t.artists == "Low Tide Tapes" && t.channel == TAPES));
        assert!(page.banner.unwrap().ends_with("w1060") && page.art.unwrap().ends_with("s900"));
    }

    #[test]
    fn a_playlist_s_link_opens_whole_while_youtube_refuses_songs() {
        let found = refused_songs(answered, || open(QUIET)).unwrap();
        // Both pages of it, never what is recommended after it; and what its heading counts
        // besides is said to be left out.
        assert_eq!(found.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["youtube:listVideo01", "youtube:listVideo02", "youtube:listVideo03", "youtube:listVideo04"]);
        assert_eq!((found.title.as_str(), found.sub.as_str()), ("Quiet Hours", "Kestrel \u{b7} 1 deleted or private video left out"));
        assert_eq!((found.tracks[1].artists.as_str(), found.tracks[1].channel.as_str()), ("Paper Lanterns", "https://www.youtube.com/channel/UCdemoPaperLanterns00001"));
        assert_eq!(found.tracks[3].duration_ms, 4_038_000);
        assert!(!found.single);
    }

    /// A page of it that didn't come: never shown short (it is yt-dlp's to list then).
    #[test]
    fn a_playlist_is_never_shown_short() {
        let found = refused_songs(|url, body| if body.is_some_and(|b| b.to_string().contains("demo-page-2")) { None } else { answered(url, body) }, || playlist(QUIET));
        assert!(found.is_none());
        // Nor when it came with nothing in it that can be read.
        let found = refused_songs(|url, body| if body.is_some_and(|b| b.to_string().contains("demo-page-2")) { Some(serde_json::json!({ "something": "else" })) } else { answered(url, body) }, || playlist(QUIET));
        assert!(found.is_none());
        let gone = refused_songs(answered, || playlist("https://www.youtube.com/playlist?list=PLdemoNobodys0001"));
        assert!(gone.unwrap().is_err());
    }

    #[test]
    fn a_handle_leads_to_its_channel_or_to_nobody() {
        refused_songs(answered, || {
            assert_eq!(channel("https://www.youtube.com/@LowTideTapes").unwrap().link, TAPES);
            assert_eq!(channel("https://www.youtube.com/@nobody").err().as_deref(), Some(CHANNEL_GONE));
            assert_eq!(channel("https://www.youtube.com/channel/UCdemoClosedLongAgo00001").err().as_deref(), Some(CHANNEL_GONE));
        });
    }

    /// Its page not read, a channel's feed still lists its last uploads.
    #[test]
    fn a_channel_s_feed_stands_in_for_its_page() {
        let page = refused_songs(|url, body| if url.contains("/browse") { None } else { answered(url, body) }, || channel(TAPES)).unwrap();
        assert_eq!(page.name, "Low Tide Tapes");
        assert_eq!(page.tracks.iter().map(|t| (t.uri.as_str(), t.name.as_str())).collect::<Vec<_>>(), [("youtube:tapesVid002", "Night Drive & Rain \"Live\""), ("youtube:tapesVid003", "Low Tide")]);
    }

    /// "Too many requests" for a list closes the lists' gate alone, and nothing more is
    /// asked: neither the feed nor yt-dlp. Songs still come.
    #[test]
    fn a_refused_list_closes_only_the_lists_gate_and_asks_no_more() {
        static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn refusing(url: &str, _: Option<&Value>) -> Option<Value> {
            ASKED.lock().unwrap().push(url.to_owned());
            YOUTUBE_BROWSE.gate().unwrap().refused(None);
            None
        }
        refused_songs(refusing, || {
            gates::open(&YOUTUBE_MEDIA);
            let e = channel(TAPES).err().unwrap();
            assert!(crate::limits::is_limit_words(&e, "YouTube"), "{e}");
            assert!(YOUTUBE_BROWSE.limited() && !YOUTUBE_MEDIA.limited() && !refused());
            assert!(open(QUIET).is_err());
        });
        assert_eq!(ASKED.lock().unwrap().len(), 1, "{:?}", ASKED.lock().unwrap());
    }

    /// A length no video has is the longest there is, not a stop (nor a short one).
    #[test]
    fn a_length_past_all_sense_is_only_very_long() {
        let row = |text: &str| serde_json::json!({ "contentId": "tapesVid002", "contentImage": { "thumbnailBadgeViewModel": { "text": text } }, "metadata": { "lockupMetadataViewModel": { "title": { "content": "Low Tide" } } } });
        assert_eq!(lockup(&row("9:15")).unwrap().duration_ms, 555_000);
        let old = |text: &str| listed(&serde_json::json!({ "videoId": "tapesVid002", "title": { "simpleText": "Low Tide" }, "lengthText": { "simpleText": text } }), "ownerText").unwrap().duration_ms;
        assert_eq!(old("9:15"), 555_000);
        for text in ["9999999:00", "99999999999:00:00"] {
            assert_eq!(lockup(&row(text)).unwrap().duration_ms, u32::MAX, "{text}");
        }
        assert_eq!(old("9999999:00"), u32::MAX);
        assert_eq!(old("4000000000:00:00"), u32::MAX);
    }

    /// A channel's id goes into the address its feed is asked for at: only what an id is
    /// made of is one.
    #[test]
    fn a_channel_s_id_is_letters_digits_and_two_signs() {
        assert_eq!(ChannelLink::of(TAPES).unwrap().to_string(), TAPES);
        assert_eq!(channel_id(TAPES), Ok(Some("UCdemoLowTideTapes000001".into())));
        assert!(is_channel_id("UC_demo-123"));
        for id in ["UCdemo1234567890&foo=bar", "UCdemo%26foo", "UCdemo=1", "UCdemo.x", "UCd\u{e9}mo", "UC", "XXdemo", ""] {
            let link = format!("https://www.youtube.com/channel/{id}");
            assert!(!is_channel_id(id) && ChannelLink::of(&link).is_none(), "{id}");
            assert_eq!(channel_id(&link), Err(CHANNEL_GONE.to_owned()), "{id}");
        }
        let row = |id: &str| listed(&serde_json::json!({ "videoId": "tapesVid002", "title": { "simpleText": "x" }, "ownerText": { "runs": [{ "text": "x", "navigationEndpoint": { "browseEndpoint": { "browseId": id } } }] } }), "ownerText").unwrap().channel;
        assert_eq!((row("UCdemoLowTideTapes000001").as_str(), row("UCdemo&foo=bar").as_str()), (TAPES, ""));
    }

    #[test]
    fn only_a_playlist_with_a_page_is_read_as_one() {
        for (url, id) in [
            (QUIET, Some("PLdemoQuietHours01")),
            ("https://music.youtube.com/playlist?list=OLAK5uy_demo_demo", Some("OLAK5uy_demo_demo")),
            ("https://www.youtube.com/watch?v=tapesVid002&list=RDtapesVid002", None),
            ("https://www.youtube.com/playlist?list=PL\"},{\"a", None),
            ("https://www.youtube.com/watch?v=tapesVid002", None),
            // Nobody else's link, whatever it says after "list=".
            ("https://evil.example/phish?list=PLdemoQuietHours01", None),
            ("https://www.youtube.com.evil.example/playlist?list=PLdemoQuietHours01", None),
            ("https://soundcloud.com/user/sets/mix?list=PLdemoQuietHours01", None),
            ("ftp://www.youtube.com/playlist?list=PLdemoQuietHours01", None),
            ("ftp://evil.example/?list=PLdemoQuietHours01", None),
            ("https://someone@www.youtube.com/playlist?list=PLdemoQuietHours01", None),
        ] {
            assert_eq!(playlist_id(url).as_deref(), id, "{url}");
        }
    }
}
