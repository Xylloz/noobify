//! What the matcher chooses today, written down song by song: the read-only test set
//! behind docs/song-match-forensic-audit.md. Nothing here changes a choice, and
//! nothing is asked of anyone.
//!
//! Each song has the uploads YouTube's search answers with (`web`), the records of
//! YouTube Music's "Songs" (`songs`), which of them it should be (`should`) and which
//! one `searched` takes (`today`). Where the two differ the choice is KNOWN WRONG
//! TODAY: the test passes while it stays so, and fails once the matcher gets it right,
//! so whoever changes the matcher sees every song it moves and corrects it here.
//!
//! Most lists are made up, artists and all. Those in `recorded` were answered by
//! YouTube on 2026-12-20 (tests/fixtures/match-audit-recorded.json).

use super::Mark::{self, Clean, Explicit, Unknown};
use super::tests_web::{matched_kept, video};
use serde_json::{Value, json};

/// An upload or a record: its title, who it is by, its length, its plays.
type Row = (&'static str, &'static str, &'static str, u64);

struct Song {
    kind: &'static str,
    /// "artists - title", as `source_for` words it.
    query: &'static str,
    secs: u32,
    mark: Mark,
    web: &'static [Row],
    /// The records (none listed: YouTube Music gave no answer).
    songs: &'static [Row],
    /// "w0" is the first of `web`, "s0" the first of `songs`, "-" none of them.
    should: &'static str,
    today: &'static str,
    why: &'static str,
}

/// A row of YouTube Music's "Songs". (An explicit one is written "Title [E]" here.)
fn record(id: &str, title: &str, about: &str, plays: &str, explicit: bool) -> Value {
    let column = |text: &str| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": text }] } } });
    let mut row = json!({ "playlistItemData": { "videoId": id }, "flexColumns": [column(title), column(about), column(plays)] });
    if explicit {
        row["badges"] = json!([{ "musicInlineBadgeRenderer": { "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" } } }]);
    }
    json!({ "musicResponsiveListItemRenderer": row })
}

/// What `searched` takes first for a song of the set, as `should` names it, and
/// whether that is kept for the month.
fn taken(s: &Song) -> (String, bool) {
    // (A search without an answer isn't kept: one with nothing like the song stands in.)
    let nothing = s.web.is_empty().then(|| video("maWeb999999", "Weather at noon", "Uploader", "0:31", "12 views"));
    let web = s.web.iter().enumerate().map(|(i, (title, by, length, plays))| video(&format!("maWeb{i:06}"), title, by, length, &format!("{plays} views"))).chain(nothing).collect();
    let songs: Vec<Value> = s.songs.iter().enumerate().map(|(i, (title, by, length, plays))| record(&format!("maSong{i:05}"), title.trim_end_matches(" [E]"), &format!("{by} • Album • {length}"), &format!("{plays} plays"), title.ends_with(" [E]"))).collect();
    let (ids, kept) = matched_kept(s.query, s.secs, web, (!songs.is_empty()).then_some(songs), s.mark);
    let first = ids.first().map_or("-".to_owned(), |id| {
        let at: usize = id.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap();
        format!("{}{at}", if id.starts_with("maWeb") { "w" } else { "s" })
    });
    (first, kept)
}

#[rustfmt::skip]
fn made_up() -> Vec<Song> {
    let song = |kind, query, web, songs, should, today, why| Song { kind, query, secs: 200, mark: Unknown, web, songs, should, today, why };
    let lasting = |secs, s: Song| Song { secs, ..s };
    let marked = |mark, s: Song| Song { mark, ..s };
    vec![
        // The official release against covers.
        song("official or cover", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:41", 90_000_000)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "the record has the record's length"),
        song("official or cover", "Nova Kade - Glass", &[("Glass (Cover)", "Mia Rowe", "3:20", 900_000)], &[("Glass", "Mia Rowe", "3:20", 90_000_000), ("Glass", "Nova Kade", "3:20", 4_000)], "s1", "s1", "only the song's own artist counts as the label"),
        song("official or cover", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000), ("Glass (Nova Kade)", "Vinyl Nights", "3:20", 50_000)], &[], "w0", "w0", "official audio beats bare title on fan channel"),
        song("official or cover", "Nova Kade - Glass", &[("Nova Kade - Glass", "Nova Kade", "3:20", 10_000_000), ("Glass", "Nova Kade Fans", "3:20", 50_000)], &[], "w0", "w0", "artist's own channel beats bare title on fan channel"),
        song("official or cover", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000), ("Glass (Nova Kade)", "Mia Rowe", "3:21", 800)], &[], "w0", "w0", "official audio beats unlabelled cover under a bare title"),
        song("official or cover", "Nova Kade - Glass", &[("Glass (Nova Kade cover)", "Mia Rowe", "3:20", 50_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[], "w1", "w1", "the word cover costs 0.25"),
        song("official or cover", "Nova Kade - Glass", &[("Glass - Nova Kade", "Mia Rowe Sings", "3:21", 50_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[], "w1", "w1", "official audio earns 0.10"),
        song("official or cover", "Nova Kade - Glass", &[("Nova Kade - Glass (Piano)", "Keys at Night", "3:20", 50_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[("Glass", "Piano Tribute Players", "3:20", 900_000)], "w1", "w1", "piano and tribute cost"),
        song("official or cover", "Nova Kade - Glass", &[("Glass (Nova Kade)", "Vinyl Nights", "3:20", 50_000)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "the label's own record beats a fan's bare title"),
        // Live takes.
        song("live", "Nova Kade - Glass", &[("Nova Kade - Glass (Live)", "Nova Kade", "3:20", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[], "w1", "w1", "the word live costs 0.15"),
        song("live", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[("Glass (Live)", "Nova Kade", "3:21", 50_000_000)], "w0", "w0", "live Topic record no longer earns the studio +0.25 bonus"),
        song("live", "Nova Kade - Glass", &[("Nova Kade - Glass (En Vivo)", "Nova Kade", "3:21", 100_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[], "w1", "w1", "live is only known in English, but the artist's own official audio comes first (plays decided, up to m4)"),
        song("live", "Nova Kade - Glass", &[("Nova Kade - Glass (Live at Red Hall)", "Nova Kade", "4:05", 900_000_000)], &[("Glass", "Nova Kade", "3:20", 4_000)], "s0", "s0", "more than 30 s off is left out"),
        song("live", "Nova Kade - Glass - Live at Red Hall", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:24", 90_000_000)], &[("Glass (Live at Red Hall)", "Nova Kade", "3:20", 400_000)], "s0", "w0", "the words after the dash are looked for, those in brackets are thrown away: the right record is left out"),
        song("live", "Nova Kade - Glass (Live)", &[], &[("Glass", "Nova Kade", "3:20", 90_000_000), ("Glass (Live)", "Nova Kade", "3:20", 400_000)], "s1", "s0", "a live song asked for does not count for a live record, nor against another"),
        // Remixes.
        song("remix", "Nova Kade - Glass", &[("Nova Kade - Glass (Kilo Remix)", "Nova Kade", "3:20", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[], "w1", "w1", "the word remix costs 0.25"),
        song("remix", "Nova Kade - Glass - Kilo Remix", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:24", 90_000_000)], &[("Glass (Kilo Remix)", "Nova Kade", "3:20", 400_000)], "s0", "w0", "the words after the dash are looked for, those in brackets are thrown away"),
        song("remix", "Nova Kade - Glass (Kilo Remix)", &[], &[("Glass", "Nova Kade", "3:22", 90_000_000), ("Glass (Kilo Remix)", "Nova Kade", "3:20", 400_000)], "s1", "s0", "a remix asked for does not count for the remix; then plays decide"),
        lasting(250, song("remix", "Nova Kade - Glass (Kilo Remix)", &[], &[("Glass", "Nova Kade", "3:20", 90_000_000), ("Glass (Kilo Remix)", "Nova Kade", "4:10", 400_000)], "s1", "s1", "the length tells them apart")),
        song("remix", "Nova Kade - Glass", &[], &[("Glass (Kilo Remix) [E]", "Nova Kade", "3:20", 900_000), ("Glass", "Nova Kade", "3:20", 900_000)], "s1", "s0", "brackets are thrown away, so the explicit remix passes for the explicit twin of the song, which loses 0.50 for it"),
        marked(Explicit, song("remix", "Nova Kade - Glass", &[], &[("Glass (Kilo Remix) [E]", "Nova Kade", "3:24", 90_000_000), ("Glass", "Nova Kade", "3:24", 40_000_000)], "s1", "s0", "explicit earns 0.30 where the song is known to be, more than remix costs")),
        // Sped up, slowed, looped.
        song("sped up or slowed", "Nova Kade - Glass", &[("Nova Kade - Glass (Sped Up)", "Fast Songs", "2:52", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "said, and shorter"),
        song("sped up or slowed", "Nova Kade - Glass", &[("Nova Kade - Glass (Slowed + Reverb)", "Night Drive", "3:49", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "said, and longer"),
        song("sped up or slowed", "Nova Kade - Glass", &[("Nightcore - Glass (Nova Kade)", "Night Drive", "3:20", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "nightcore costs 0.20"),
        song("sped up or slowed", "Nova Kade - Glass", &[("Nova Kade - Glass 1 Hour Loop", "Night Drive", "1:00:00", 900_000_000)], &[("Glass", "Nova Kade", "3:20", 4_000)], "s0", "s0", "more than 30 s off is left out"),
        lasting(0, song("sped up or slowed", "Nova Kade - Glass", &[("Nova Kade - Glass", "Fast Songs", "2:31", 90_000_000), ("Nova Kade - Glass", "Nova Kade", "3:20", 1_000_000)], &[], "w1", "w0", "with no length known the artist's own channel earns nothing; then plays decide")),
        // Karaoke.
        song("karaoke", "Nova Kade - Glass", &[("Glass (Karaoke Version) Nova Kade", "Sing King", "3:20", 90_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "karaoke costs 0.40"),
        song("karaoke", "Nova Kade - Glass", &[("Glass (Originally Performed by Nova Kade)", "Party Tracks", "3:20", 4_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[], "w1", "w1", "originally performed costs 0.40"),
        song("karaoke", "Nova Kade - Glass", &[("Glass (In the Style of Nova Kade)", "Party Tracks", "3:20", 4_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[], "w1", "w1", "without fan bare-title 0.30, official audio beats unlabelled style-of karaoke"),
        song("karaoke", "Nova Kade - Glass", &[("Glass (Nova Kade Backing Track)", "Party Tracks", "3:20", 4_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000)], &[], "w1", "w1", "without fan bare-title 0.30, official audio beats unlabelled backing track"),
        song("karaoke", "Nova Kade - Glass", &[], &[("Glass (Instrumental)", "Nova Kade", "3:20", 90_000_000), ("Glass", "Nova Kade", "3:20", 4_000)], "s1", "s1", "instrumental costs 0.20"),
        // The same title by somebody else, or another song of theirs.
        song("same title", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[("Glass", "Otto Lind", "3:20", 900_000_000)], "w0", "w0", "the artist is worth 0.30"),
        song("same title", "Nova Kade - Glass", &[], &[("Glass", "Otto Lind", "3:21", 900_000_000)], "-", "s0", "with the song nowhere, another of its title and length is taken, and kept for the month"),
        song("same title", "Ren - Glass", &[("Glass", "Karen Lowe", "3:20", 4_000), ("Ren - Glass (Official Audio)", "Ren", "3:20", 10_000_000)], &[], "w1", "w1", "without fan bare-title 0.30, Ren's official audio beats Karen Lowe's bare title"),
        song("same title", "Nova Kade - Glass", &[], &[("Glass House", "Nova Kade", "3:19", 900_000_000), ("Glass", "Nova Kade", "3:20", 1_000_000)], "s1", "s1", "Topic +0.25 applies only to the exact title, not longer titles"),
        song("same title", "Nova Kade - Glass", &[], &[("Glass Pt. 2", "Nova Kade", "3:18", 900_000_000), ("Glass", "Nova Kade", "3:20", 1_000_000)], "s1", "s1", "Topic +0.25 applies only to the exact title, not Pt. 2"),
        song("same title", "Nova Kade - Stay With Me", &[], &[("Stay", "Nova Kade", "3:21", 900_000_000), ("Stay With Me", "Nova Kade", "3:20", 1_000_000)], "s1", "s1", "exact-title check no longer cuts at 'with', so Stay With Me beats Stay"),
        song("same title", "Nova Kade - Glass", &[], &[("Glass (Nova's Version)", "Nova Kade", "3:21", 900_000_000), ("Glass", "Nova Kade", "3:20", 1_000_000)], "s1", "s1", "unrequested bracketed re-recording no longer earns Topic +0.25"),
        song("same title", "Nova Kade - Glass", &[], &[("Glass (Demo)", "Nova Kade", "3:20", 900_000_000), ("Glass", "Nova Kade", "3:20", 4_000)], "s1", "s1", "demo costs 0.15"),
        // Long and short versions.
        song("long and short", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:41", 900_000_000), ("Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", 4_000_000)], &[], "w1", "w1", "meant so: the video is cut 21 s longer than the record"),
        song("long and short", "Nova Kade - Glass", &[("Nova Kade - Glass (Extended Mix)", "Nova Kade", "3:45", 900_000_000)], &[("Glass", "Nova Kade", "3:20", 4_000)], "s0", "s0", "extended costs, and so does the length"),
        song("long and short", "Nova Kade - Glass", &[("Nova Kade - Glass (Radio Edit)", "Nova Kade", "3:20", 900_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "radio edit costs 0.35"),
        lasting(340, song("long and short", "Nova Kade - Glass", &[], &[("Glass (Single)", "Nova Kade", "3:20", 900_000_000), ("Glass", "Nova Kade", "5:40", 4_000)], "s1", "s1", "the length tells them apart")),
        lasting(245, song("long and short", "Nova Kade - Glass", &[("Nova Kade - Glass (full)", "Vinyl Nights", "4:02", 900)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "w0", "the catalogue's length is 45 s off the record's: the official one is left out whole")),
        // What a catalogue puts after a dash.
        song("after a dash", "Nova Kade - Glass - 2011 Remaster", &[("Nova Kade - Glass 2011 Remaster", "Vinyl Nights", "3:26", 900)], &[("Glass (2011 Remaster)", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "edition tail after dash no longer rules out the label record"),
        song("after a dash", "Nova Kade - Glass House - Remastered 2011", &[("Nova Kade - Glass House remastered, louder", "Vinyl Nights", "3:26", 900)], &[("Glass House", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "edition tail after dash no longer rules out the label record"),
        song("after a dash", "Nova Kade - The Long Way Home - Remastered 2011", &[("Nova Kade - The Long Way Home Remastered 2011", "Vinyl Nights", "3:20", 900)], &[("The Long Way Home", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "a long title survives: four words of six"),
        song("after a dash", "Nova Kade - Glass - Single Version", &[("Nova Kade - Glass (Live)", "Nova Kade", "4:30", 40_000_000)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "single version after dash no longer rules out the label record"),
        song("after a dash", "Nova Kade - Glass - From \"Dust\"", &[("Nova Kade - Glass (from Dust) reaction", "Two Guys React", "9:12", 40_000)], &[("Glass (From \"Dust\")", "Nova Kade", "3:20", 40_000_000)], "s0", "w0", "nothing fits, so YouTube's first is played, whatever it is"),
        song("after a dash", "Nova Kade - Glass (2011 Remaster)", &[("Nova Kade - Glass 2011 Remaster", "Vinyl Nights", "3:20", 900)], &[("Glass (2011 Remaster)", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "the same words in brackets do no harm"),
        // Explicit and cleaned up.
        marked(Explicit, song("explicit or clean", "Nova Kade - Glass", &[], &[("Glass", "Nova Kade", "3:20", 900_000_000), ("Glass [E]", "Nova Kade", "3:20", 4_000)], "s1", "s1", "the mark decides")),
        marked(Clean, song("explicit or clean", "Nova Kade - Glass", &[], &[("Glass [E]", "Nova Kade", "3:20", 900_000_000), ("Glass", "Nova Kade", "3:20", 4_000)], "s1", "s1", "the mark decides")),
        song("explicit or clean", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 4_000)], &[("Glass [E]", "Otto Lind", "3:20", 900_000_000)], "w0", "w0", "another's explicit record stays behind"),
        // Names the comparing trips on.
        song("names", "Juno X - Glass", &[("Juno X - Glass (Official Audio)", "Juno X", "3:20", 10_000_000), ("Glass (Juno X)", "Vinyl Nights", "3:20", 900)], &[], "w0", "w1", "everything from x on is cut off the upload's title, the song's name with it: left out"),
        song("names", "Sleep With Owls - Glass", &[("Sleep With Owls - Glass (Official Audio)", "Sleep With Owls", "3:20", 10_000_000), ("Glass (Sleep With Owls)", "Vinyl Nights", "3:20", 900)], &[], "w0", "w1", "everything from with on is cut off the upload's title: left out"),
        song("names", "Nova Kade, Mia Rowe - Glass", &[("Nova Kade x Mia Rowe - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000), ("Nova Kade & Mia Rowe - Glass (Lyrics)", "Lyric Corner", "3:20", 900)], &[], "w0", "w1", "everything from x on is cut off the upload's title: left out"),
        song("names", "Édith Olé - Canción", &[("Edith Ole - Cancion (Official Audio)", "Edith Ole", "3:20", 4_000), ("Canción de cuna", "Otto Lind", "3:20", 900_000_000)], &[], "w0", "w0", "accents are read as plain letters"),
        song("names", "A$H Rowe - Glass", &[("ASH Rowe - Glass (Official Audio)", "ASH Rowe", "3:20", 4_000), ("Glass", "Otto Lind", "3:20", 900_000_000)], &[], "w0", "w0", "signs are read as letters"),
        song("names", "Live Wire - Glass", &[("Live Wire - Glass (Official Audio)", "Live Wire", "3:20", 4_000), ("Live Wire - Glass (Live)", "Live Wire", "3:20", 900_000)], &[], "w0", "w0", "the band's own name is no live take"),
        // Other scripts.
        song("other scripts", "青空バンド - 夜明け", &[("青空バンド「夜明け」Official Music Video", "青空バンド", "3:45", 90_000_000)], &[("夜明け", "青空バンド", "3:20", 4_000_000)], "s0", "s0", "written alike on both sides"),
        song("other scripts", "Aozora Band - Yoake", &[("青空バンド「夜明け」Official Audio", "Aozora Band", "3:20", 90_000_000), ("Yoake - Aozora Band (violin)", "Strings at Night", "3:20", 900)], &[], "w0", "w1", "the official title is in another script: left out, and the cover in plain letters is all that is left"),
        song("other scripts", "Северный Ветер - Звезда", &[("Северный Ветер - Звезда (Official Audio)", "Северный Ветер", "3:20", 4_000_000), ("Звезда (кавер)", "Otto Lind", "3:20", 900)], &[], "w0", "w0", "written alike on both sides"),
        song("other scripts", "Severny Veter - Zvezda", &[("Северный Ветер - Звезда (Official Audio)", "Severny Veter", "3:20", 4_000_000), ("Severny Veter - Zvezda (cover)", "Otto Lind", "3:20", 900)], &[], "w0", "w1", "the official title is in another script: left out, and the cover is all that is left"),
        song("other scripts", "밤하늘 - 유리", &[("밤하늘 - 유리 (Official Audio)", "밤하늘", "3:20", 4_000_000), ("유리 - 밤하늘 (Cover)", "Otto Lind", "3:20", 900_000_000)], &[], "w0", "w0", "written alike on both sides"),
        song("other scripts", "Nova Kade - Glass", &[("Nova Kade - Glass (кавер)", "Otto Lind", "3:20", 90_000_000), ("Nova Kade - Glass", "Nova Kade", "3:20", 4_000)], &[], "w1", "w1", "cover is only known in English, but the artist's own channel earns 0.10"),
        // When it was decided.
        song("time of the decision", "Nova Kade - Glass", &[("Nova Kade Glass hq", "Vinyl Nights", "3:20", 50_000)], &[], "-", "w0", "YouTube Music gave no answer that once, and the fan's copy is kept for the month"),
        song("time of the decision", "Nova Kade - Glass", &[("Nova Kade Glass hq", "Vinyl Nights", "3:20", 50_000)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "the same song with YouTube Music's answer there"),
    ]
}

/// Further made-up lists (56 songs, artists and all) aimed specifically at the two
/// prototype fixes: mostly songs that come out right today and could regress, plus
/// targeted edition-dash and bare-title cases. Every list here is made up.
#[rustfmt::skip]
fn further_made_up() -> Vec<Song> {
    let song = |kind, query, web, songs, should, today, why| Song { kind, query, secs: 200, mark: Unknown, web, songs, should, today, why };
    let lasting = |secs, s: Song| Song { secs, ..s };
    let marked = |mark, s: Song| Song { mark, ..s };
    vec![
        // Live, remix, acoustic, named mix/edit, demo, instrumental, sped up, re-recording after a dash (must keep full weight).
        song("dash: other recording", "Nova Kade - Glass - Live", &[("Nova Kade - Glass - Live", "Nova Kade", "3:20", 1_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 90_000_000)], &[], "w0", "w0", "live after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Acoustic", &[("Nova Kade - Glass - Acoustic", "Nova Kade", "3:20", 500_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 90_000_000)], &[], "w0", "w0", "acoustic after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Demo", &[("Nova Kade - Glass - Demo", "Nova Kade", "3:20", 100_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 90_000_000)], &[], "w0", "w0", "demo after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Instrumental", &[("Nova Kade - Glass - Instrumental", "Nova Kade", "3:20", 100_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 90_000_000)], &[], "w0", "w0", "instrumental after dash must keep full weight"),
        lasting(170, song("dash: other recording", "Nova Kade - Glass - Sped Up", &[("Nova Kade - Glass - Sped Up", "Nova Kade", "2:50", 200_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:05", 90_000_000)], &[], "w0", "w0", "sped up after dash must keep full weight")),
        song("dash: other recording", "Nova Kade - Glass - Nova's Version", &[("Nova Kade - Glass - Nova's Version", "Nova Kade", "3:20", 500_000)], &[("Glass", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "re-recording after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Club Mix", &[("Nova Kade - Glass - Club Mix", "Nova Kade", "3:20", 500_000)], &[("Glass", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "named mix after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Radio Edit", &[("Nova Kade - Glass - Radio Edit", "Nova Kade", "3:20", 500_000)], &[("Glass", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "named edit after dash must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - 2019 Mix", &[("Nova Kade - Glass - 2019 Mix", "Nova Kade", "3:20", 500_000)], &[("Glass", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "year mix without mono/stereo must keep full weight"),
        song("dash: other recording", "Nova Kade - Glass - Live Remastered", &[("Nova Kade - Glass - Live Remastered", "Nova Kade", "3:20", 500_000)], &[("Glass", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "mixed live and remastered tail must keep full weight"),
        // Titles with a dash of their own, or holding an edition word itself (must stay whole).
        song("dash: real title", "Nova Kade - Part One - The Fall", &[], &[("Part One", "Nova Kade", "3:20", 90_000_000), ("Part One - The Fall", "Nova Kade", "3:20", 1_000_000)], "s1", "s1", "real dash title must stay whole"),
        song("dash: real title", "Nova Kade - Alpha - Omega", &[], &[("Alpha", "Nova Kade", "3:20", 90_000_000), ("Alpha - Omega", "Nova Kade", "3:20", 500_000)], "s1", "s1", "short real dash title must stay whole"),
        song("dash: real title", "Nova Kade - Remastered", &[], &[("Remastered", "Nova Kade", "3:20", 1_000_000), ("Other Song", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "title that is the word remastered stays whole"),
        song("dash: real title", "Nova Kade - Mono", &[], &[("Mono", "Nova Kade", "3:20", 1_000_000), ("Stereo", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "title that is the word mono stays whole"),
        song("dash: real title", "Nova Kade - Spider-Man", &[], &[("Spider-Man", "Nova Kade", "3:20", 1_000_000), ("Spider", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "intra-word hyphen stays whole"),
        song("dash: real title", "Nova Kade - Stereo Hearts", &[], &[("Stereo Hearts", "Nova Kade", "3:20", 1_000_000), ("Hearts", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "title holding the word stereo stays whole"),
        song("dash: real title", "Nova Kade - Odyssey - 2001", &[], &[("Odyssey - 2001", "Nova Kade", "3:20", 500_000), ("Odyssey", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "bare year after dash is not an edition"),
        // Edition tails after a dash (fixed by cause 1).
        song("dash: edition", "Nova Kade - Glass - Mono Mix", &[("Nova Kade - Glass Mono Mix fan", "Vinyl Nights", "3:25", 900)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "mono mix after dash no longer rules out the label record"),
        song("dash: edition", "Nova Kade - Glass - Stereo Mix", &[("Nova Kade - Glass Stereo Mix fan", "Vinyl Nights", "3:25", 900)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "stereo mix after dash no longer rules out the label record"),
        song("dash: edition", "Nova Kade - Glass - Remastered", &[("Nova Kade - Glass Remastered HQ", "Vinyl Nights", "3:25", 900)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "yearless remastered after dash no longer rules out the label record"),
        song("dash: edition", "Nova Kade - Glass - Album Version", &[("Nova Kade - Glass Album Version", "Vinyl Nights", "3:25", 900)], &[("Glass", "Nova Kade", "3:20", 40_000_000)], "s0", "s0", "album version after dash no longer rules out the label record"),
        song("dash: edition", "Nova Kade - Alpha - Omega - Remastered 2011", &[("Nova Kade - Alpha Omega Remastered 2011", "Vinyl Nights", "3:26", 900)], &[("Alpha - Omega", "Nova Kade", "3:20", 40_000_000), ("Alpha", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "only the trailing edition is stripped, keeping the real dash"),
        // Covers on big channels.
        song("covers on big channels", "Nova Kade - Glass", &[("Nova Kade - Glass (Cover)", "Mega Covers", "3:20", 500_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 5_000)], &[], "w1", "w1", "labelled cover on big channel loses to official audio"),
        song("covers on big channels", "Nova Kade - Glass", &[("Glass (Acoustic Cover)", "Big Channel", "3:20", 200_000_000)], &[("Glass", "Nova Kade", "3:20", 10_000)], "s0", "s0", "acoustic cover loses to label record"),
        song("covers on big channels", "Nova Kade - Glass", &[("Glass", "Mega Covers", "3:20", 500_000_000)], &[("Glass", "Nova Kade", "3:20", 10_000)], "s0", "s0", "uncredited big-channel upload loses to label record"),
        song("covers on big channels", "Nova Kade - Glass", &[("Glass (Nova Kade)", "Sound Lounge", "3:20", 500_000_000)], &[("Glass", "Nova Kade", "3:20", 10_000)], "s0", "s0", "label record beats unlabelled cover on big channel under bare title"),
        // Karaoke.
        song("karaoke extra", "Nova Kade - Glass", &[("Glass (Karaoke) Nova Kade", "Sing King", "3:20", 100_000_000), ("Nova Kade - Glass", "Nova Kade", "3:20", 5_000)], &[], "w1", "w1", "karaoke on big channel loses to artist channel"),
        song("karaoke extra", "Nova Kade - Glass", &[], &[("Glass", "Karaoke Studio Sessions", "3:20", 50_000_000), ("Glass", "Nova Kade", "3:20", 5_000)], "s1", "s1", "karaoke topic record loses to artist record"),
        song("karaoke extra", "Nova Kade - Glass - Remastered 2011", &[("Nova Kade - Glass (Karaoke Version) Remastered 2011", "Sing King", "3:20", 50_000_000)], &[("Glass", "Nova Kade", "3:20", 500_000)], "s0", "s0", "label record beats karaoke repeating remastered 2011"),
        // Lengths that differ.
        song("lengths", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:35", 200_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[], "w1", "w1", "15 s longer official video loses to exact-length official audio"),
        lasting(340, song("lengths", "Nova Kade - Glass", &[], &[("Glass", "Nova Kade", "3:20", 900_000_000), ("Glass", "Nova Kade", "5:40", 10_000)], "s1", "s1", "short edit >30 s off is left out")),
        song("lengths", "Nova Kade - Glass", &[("Glass (Nova Kade)", "Vinyl Nights", "3:28", 50_000_000)], &[("Glass", "Nova Kade", "3:20", 500_000)], "s0", "s0", "8 s off bare title loses to exact-length label record"),
        lasting(340, song("lengths", "Nova Kade - Glass - Remastered 2011", &[("Nova Kade - Glass (Official Video)", "Nova Kade", "3:20", 500_000_000)], &[("Glass", "Nova Kade", "5:40", 2_000_000), ("Glass", "Nova Kade", "3:20", 90_000_000)], "s0", "s0", "edition tail stripped so exact-length 5:40 record wins over 3:20")),
        // Other scripts.
        song("other scripts extra", "青空バンド - 夜明け", &[("夜明け (青空バンド)", "Fan Channel", "3:20", 50_000_000)], &[("夜明け", "青空バンド", "3:20", 1_000_000)], "s0", "s0", "non-Latin label record beats bare title on fan channel"),
        song("other scripts extra", "青空バンド - 夜明け - 2019 Remaster", &[("青空バンド - 夜明け 2019 Remaster", "Fan Channel", "3:25", 5_000)], &[("夜明け", "青空バンド", "3:20", 10_000_000)], "s0", "s0", "English remaster suffix after CJK title no longer rules out label record"),
        song("other scripts extra", "青空バンド - 夜明け - ライブ", &[("青空バンド - 夜明け - ライブ", "青空バンド", "3:20", 200_000)], &[("夜明け", "青空バンド", "3:20", 90_000_000)], "w0", "w0", "Japanese live suffix after dash is not in edition list"),
        song("other scripts extra", "밤하늘 - 유리", &[("밤하늘 - 유리 (Official Audio)", "밤하늘", "3:20", 1_000_000)], &[("유리", "밤하늘", "3:20", 500_000)], "w0", "w0", "the artist's official audio beats the catalogue's Korean record (was the record, up to m4)"),
        // Explicit and clean pairs.
        marked(Explicit, song("explicit or clean extra", "Nova Kade - Glass", &[("Glass", "Nova Kade", "3:20", 100_000_000)], &[("Glass", "Nova Kade", "3:20", 50_000_000), ("Glass [E]", "Nova Kade", "3:20", 10_000_000)], "s1", "s1", "explicit record beats web bare title and clean twin")),
        marked(Clean, song("explicit or clean extra", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 100_000_000)], &[("Glass [E]", "Nova Kade", "3:20", 500_000_000), ("Glass", "Nova Kade", "3:20", 10_000)], "s1", "s1", "clean record beats explicit twin and official audio")),
        song("explicit or clean extra", "Nova Kade - Glass", &[("Nova Kade - Glass (Clean)", "Nova Kade", "3:20", 500_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000)], &[], "w1", "w1", "clean upload loses to unedited official audio"),
        marked(Explicit, song("explicit or clean extra", "Nova Kade - Glass - Remastered 2011", &[("Nova Kade - Glass Remastered 2011", "Vinyl Nights", "3:20", 50_000)], &[("Glass", "Nova Kade", "3:20", 50_000_000), ("Glass [E]", "Nova Kade", "3:20", 5_000_000)], "s1", "s1", "remaster dash no longer rules out explicit record")),
        // Several artists.
        song("several artists", "Nova Kade, Mia Rowe - Glass", &[("Nova Kade & Mia Rowe - Glass (Official Audio)", "Nova Kade", "3:20", 5_000_000)], &[("Glass", "Nova Kade & Mia Rowe", "3:20", 2_000_000)], "w0", "w0", "an artist's official audio beats the catalogue's record of several (was the record, up to m4)"),
        song("several artists", "Nova Kade, Mia Rowe, Otto Lind - Glass", &[("Glass (Official Video)", "Mia Rowe", "3:45", 50_000_000)], &[("Glass", "Otto Lind", "3:20", 1_000_000)], "s0", "s0", "third credited artist still counts as label record"),
        song("several artists", "Nova Kade & Mia Rowe - Glass", &[("Nova Kade & Mia Rowe - Glass (Official Audio)", "Nova Kade", "3:20", 10_000_000), ("Nova Kade & Mia Rowe - Glass (Lyrics)", "Lyric Corner", "3:20", 50_000_000)], &[], "w0", "w0", "official audio beats higher-played fan lyrics"),
        song("several artists", "A$H Rowe, Mia Rowe - Glass", &[("ASH Rowe - Glass", "ASH Rowe", "3:20", 500_000), ("ASH Rowe - Glass (Lyrics)", "Lyric Corner", "3:20", 50_000_000)], &[], "w0", "w0", "plain-spelled artist channel earns artist-channel bonus and beats fan lyrics"),
        // Label record of the wrong edition.
        song("wrong label edition", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[("Glass (Remix)", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "label remix record loses to studio official audio"),
        song("wrong label edition", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[("Glass (Instrumental)", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "label instrumental record loses to studio official audio"),
        song("wrong label edition", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[("Glass (Radio Edit)", "Nova Kade", "3:20", 90_000_000)], "w0", "w0", "label radio edit record loses to studio official audio"),
        song("wrong label edition", "Nova Kade - Glass", &[("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 1_000_000)], &[("Glass (Live)", "Nova Kade", "4:15", 90_000_000)], "w0", "w0", "long label live record is left out for length"),
        // No official upload at all.
        song("no official upload", "Nova Kade - Glass", &[("Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", 5_000_000), ("Nova Kade - Glass (Live)", "Fan Cam", "3:20", 50_000_000)], &[], "w0", "w0", "lyric copy beats fan live cam"),
        song("no official upload", "Nova Kade - Glass", &[("Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", 5_000_000), ("Nova Kade - Glass (Cover)", "Mia Rowe", "3:20", 50_000_000)], &[], "w0", "w0", "lyric copy beats cover"),
        song("no official upload", "Nova Kade - Glass", &[("Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", 5_000_000), ("Nova Kade - Glass (Sped Up)", "Fast Songs", "2:55", 50_000_000)], &[], "w0", "w0", "lyric copy beats sped-up upload"),
        song("no official upload", "Nova Kade - Glass", &[("Nova Kade - Glass (HQ)", "Vinyl Nights", "3:20", 500_000), ("Nova Kade - Glass (HQ)", "Tape Deck", "3:35", 50_000_000)], &[], "w0", "w0", "exact-length fan copy beats 15 s longer fan copy"),
        song("no official upload", "Nova Kade - Glass", &[("Nova Kade - Glass", "Vinyl Nights", "3:20", 10_000_000), ("Nova Kade - Glass", "Tape Deck", "3:20", 5_000)], &[], "w0", "w0", "higher-played fan copy wins when no official upload exists"),
        // Artist channel bare title edge cases.
        song("official or cover extra", "Nova Kade - Glass", &[("Glass (Live)", "Nova Kade", "3:20", 500_000_000), ("Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", 10_000)], &[], "w1", "w1", "studio official audio beats live take with bare title after brackets"),
        song("official or cover extra", "Nova Kade - Glass", &[("Glass", "Nova Kade", "3:20", 500_000), ("Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", 50_000_000)], &[], "w0", "w0", "bare title on artist channel beats higher-played fan lyrics"),
    ]
}

/// Every case from the opposite-model regression audit that is right at c327c3f
/// (made-up lists, artists included): none of these may regress.
#[rustfmt::skip]
fn audit_guard_cases() -> Vec<Song> {
    let song = |kind, query, web, songs, should, today, why| Song { kind, query, secs: 200, mark: Unknown, web, songs, should, today, why };
    let marked = |mark, s: Song| Song { mark, ..s };
    vec![
        // 1e, 1f: no official upload, fan bare title.
        song("audit 1e", "Nova Kade - Harbor", &[("Harbor (Nova Kade)", "Vinyl Nights", "3:20", 2_000), ("Nova Kade - Harbor (Official Live Video)", "Nova Kade", "3:20", 900_000_000)], &[], "w0", "w0", "1e: fan studio copy beats artist official live video"),
        song("audit 1f", "Nova Kade - Harbor", &[("Harbor (Nova Kade)", "Vinyl Nights", "3:20", 2_000), ("Nova Kade - Harbor Lights", "Fan Channel", "3:20", 50_000_000)], &[], "w0", "w0", "1f: fan studio copy beats fan upload of longer different song"),
        // 2a-2e, 2j: <Artist> Official, label channel, CJK Official.
        song("audit 2a", "Nova Kade - Harbor", &[("Harbor", "Nova Kade Official", "3:20", 40_000), ("Nova Kade - Harbor (Lyrics)", "Lyric Corner", "3:20", 50_000_000)], &[], "w0", "w0", "2a: <Artist> Official bare title beats fan lyrics"),
        song("audit 2b", "Nova Kade - Harbor", &[("Harbor", "Nova Kade Official", "3:20", 40_000_000), ("Nova Kade - Harbor (Official Video)", "Fan Reupload", "3:20", 900)], &[], "w0", "w0", "2b: <Artist> Official bare title beats fan Official Video copy"),
        song("audit 2c", "Nova Kade - Harbor", &[("Harbor", "Nova Kade Official", "3:20", 40_000_000)], &[("Harbor Lights", "Nova Kade", "3:20", 50_000_000)], "w0", "w0", "2c: <Artist> Official bare title beats Topic longer different song"),
        song("audit 2d", "Nova Kade - Harbor", &[("Harbor", "Nova Kade Official", "3:20", 40_000_000)], &[("Harbor (Live)", "Nova Kade", "3:20", 50_000_000)], "w0", "w0", "2d: <Artist> Official bare title beats Topic live record"),
        song("audit 2e", "Nova Kade - Harbor", &[("Harbor (Nova Kade)", "Sub Label Records", "3:20", 40_000_000)], &[("Harbor (Acoustic)", "Nova Kade", "3:20", 50_000_000)], "w0", "w0", "2e: label channel studio upload beats Topic acoustic record"),
        song("audit 2j", "青空バンド - 夜明け", &[("夜明け", "青空バンド Official", "3:20", 5_000_000)], &[("夜明け (ライブ)", "青空バンド", "3:20", 10_000_000)], "w0", "w0", "2j: CJK <Artist> Official bare title beats Topic Japanese live record"),
        // 4c-4f: own channel audio vs own video, Topic live, Topic alternate take, own other song.
        song("audit 4c", "Nova Kade - Harbor", &[("Harbor", "Nova Kade", "3:20", 5_000_000), ("Nova Kade - Harbor (Official Video)", "Nova Kade", "3:20", 900_000_000)], &[], "w1", "w1", "4c: own Official Video at the record's length beats a bare title, the catalogue's copy (was the copy, up to m4)"),
        song("audit 4d", "Nova Kade - Harbor", &[("Harbor", "Nova Kade", "3:20", 4_000)], &[("Harbor (Live)", "Nova Kade", "3:20", 50_000_000)], "w0", "w0", "4d: own bare-title audio beats Topic live record"),
        song("audit 4e", "Nova Kade - Harbor", &[("Harbor", "Nova Kade", "3:20", 5_000_000)], &[("Harbor (Alternate Take)", "Nova Kade", "3:20", 1_000_000)], "w0", "w0", "4e: own bare-title audio beats Topic alternate take"),
        song("audit 4f", "Nova Kade - Harbor", &[("Harbor", "Nova Kade", "3:20", 4_000), ("Nova Kade - Harbor Lights", "Nova Kade", "3:20", 900_000_000)], &[], "w0", "w0", "4f: own bare-title audio beats own longer different song"),
        // 5a, 5c: explicit wanted.
        marked(Explicit, song("audit 5a", "Nova Kade - Harbor", &[("Harbor", "Nova Kade", "3:20", 5_000_000)], &[("Harbor (Kilo Remix) [E]", "Nova Kade", "3:20", 1_000_000)], "w0", "w0", "5a: own audio beats explicit remix record")),
        marked(Explicit, song("audit 5c", "Nova Kade - Harbor", &[("Harbor (Explicit)", "Nova Kade", "3:20", 5_000_000)], &[("Harbor", "Nova Kade", "3:20", 100_000)], "w0", "w0", "5c: own (Explicit) upload beats unmarked Topic record")),
        // 7a-7e, 7g-7i, 7k: edition dashes.
        song("audit 7a", "Nova Kade - Harbor - Mono", &[("Nova Kade - Harbor - Mono", "Nova Kade", "3:20", 40_000)], &[("Harbor", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7a: - Mono prefers Mono upload over plain Topic record"),
        song("audit 7b", "Nova Kade - Harbor - Single Version", &[("Nova Kade - Harbor - Single Version", "Nova Kade", "3:20", 40_000)], &[("Harbor", "Nova Kade", "3:27", 5_000_000)], "w0", "w0", "7b: - Single Version prefers Single Version over 7s longer plain record"),
        song("audit 7c", "Nova Kade - Harbor - Original Version", &[("Nova Kade - Harbor - Original Version", "Nova Kade", "3:20", 40_000)], &[("Harbor (Rerecorded)", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7c: - Original Version beats Topic (Rerecorded)"),
        song("audit 7d", "Nova Kade - Harbor Light - Live - 2011 Remaster", &[("Nova Kade - Harbor Light - Live - 2011 Remaster", "Nova Kade", "3:20", 40_000)], &[("Harbor Light", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7d: - Live - 2011 Remaster stays live instead of returning studio record"),
        song("audit 7e", "Nova Kade - Harbor Light - Acoustic - 2011 Remaster", &[("Nova Kade - Harbor Light - Acoustic - 2011 Remaster", "Nova Kade", "3:20", 40_000)], &[("Harbor Light", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7e: - Acoustic - 2011 Remaster stays acoustic instead of returning studio record"),
        song("audit 7g", "Nova Kade - Harbor - 2011 Remaster", &[("Nova Kade - Harbor (2011 Remaster)", "Vinyl Nights", "3:20", 2_000)], &[("Harbor (2011 Remix)", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7g: - 2011 Remaster beats Topic (2011 Remix)"),
        song("audit 7h", "Nova Kade - Harbor - 2011 Remaster", &[], &[("Harbor - 2011 Remaster", "Nova Kade", "3:20", 100_000), ("Harbor - 2023 Remaster", "Nova Kade", "3:20", 5_000_000)], "s0", "s0", "7h: - 2011 Remaster prefers 2011 Remaster over 2023 Remaster"),
        song("audit 7i", "Nova Kade - Harbor - Remastered", &[("Nova Kade - Harbor - Remastered", "Vinyl Nights", "3:20", 2_000)], &[("Harbor (Live)", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7i: - Remastered beats Topic (Live) record"),
        song("audit 7k", "Nova Kade - Harbor - Stereo", &[("Nova Kade - Harbor - Stereo", "Nova Kade", "3:20", 900)], &[("Harbor Nights", "Nova Kade", "3:20", 5_000_000)], "w0", "w0", "7k: - Stereo beats Topic longer different song Harbor Nights"),
    ]
}

/// The lists YouTube and YouTube Music answered with, in the order they came. (Channels
/// that are neither the artist's nor change the score have been renamed "Uploader N".)
fn recorded() -> Value {
    serde_json::from_str(include_str!("../../tests/fixtures/match-audit-recorded.json")).unwrap()
}

#[derive(Clone, Copy)]
enum Replay {
    /// Both YouTube web search and YouTube Music Songs as recorded.
    AsRecorded,
    /// YouTube Music gave no answer (`songs = None`).
    YtmSilent,
    /// The expected record is removed from YouTube Music's `songs` list.
    ExpectedRemoved(&'static str),
}

/// What `searched` takes for the recorded list `at`, asked for by `query`, under `way`.
fn taken_recorded_way(at: usize, query: &str, way: Replay) -> (String, bool) {
    let all = recorded();
    let list = &all[at];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let web = list["web"].as_array().unwrap().iter().map(|r| video(&text(&r[0]), &text(&r[1]), &text(&r[2]), &text(&r[3]), &text(&r[4]))).collect();
    let songs = match way {
        Replay::YtmSilent => None,
        Replay::AsRecorded => Some(list["songs"].as_array().unwrap().iter().map(|r| record(&text(&r[0]), &text(&r[1]), &text(&r[2]), &text(&r[3]), r[4] == true)).collect()),
        Replay::ExpectedRemoved(drop_id) => Some(list["songs"].as_array().unwrap().iter().filter(|r| r[0].as_str() != Some(drop_id)).map(|r| record(&text(&r[0]), &text(&r[1]), &text(&r[2]), &text(&r[3]), r[4] == true)).collect()),
    };
    let (ids, kept) = matched_kept(query, list["secs"].as_u64().unwrap() as u32, web, songs, Unknown);
    (ids.first().cloned().unwrap_or_default(), kept)
}

/// What `searched` takes for the recorded list `at`, asked for by `query`.
fn taken_recorded(at: usize, query: &str) -> (String, bool) {
    taken_recorded_way(at, query, Replay::AsRecorded)
}

/// The recorded songs: which list, the words, what it should be, what is taken today.
/// (The second words for a list are tried on the same answer: what changes is only
/// how the matcher compares, not what YouTube would have answered to them.)
const RECORDED: [(usize, &str, &str, &str); 12] = [
    (0, "Queen - Bohemian Rhapsody - Remastered 2011", "BSTsnWoslP4", "BSTsnWoslP4"),
    (0, "Queen - Bohemian Rhapsody", "BSTsnWoslP4", "BSTsnWoslP4"),
    (1, "Lil Nas X, Billy Ray Cyrus - Old Town Road - Remix", "TxcmdhjmnEE", "TxcmdhjmnEE"),
    (1, "Lil Nas X - Old Town Road (Remix)", "TxcmdhjmnEE", "TxcmdhjmnEE"),
    (2, "The Beatles - Here Comes The Sun - Remastered 2009", "xUNqsfFUwhY", "xUNqsfFUwhY"),
    (2, "The Beatles - Here Comes The Sun", "xUNqsfFUwhY", "xUNqsfFUwhY"),
    (3, "David Bowie - \"Heroes\" - 2017 Remaster", "YLp2cW7ICCU", "YLp2cW7ICCU"),
    (3, "David Bowie - \"Heroes\"", "YLp2cW7ICCU", "YLp2cW7ICCU"),
    (4, "YOASOBI - アイドル", "m9SMT5ipbxk", "m9SMT5ipbxk"),
    (5, "Michael Jackson - Billie Jean", "Zi_XLOBDo_Y", "Zi_XLOBDo_Y"),
    (6, "Journey - Don't Stop Believin' (2022 Remaster)", "mM3Vmn4pdog", "mM3Vmn4pdog"),
    (6, "Journey - Don't Stop Believin' - 2022 Remaster", "mM3Vmn4pdog", "mM3Vmn4pdog"),
];

const MOVED: &str = "the matcher chooses otherwise now; correct the set and the report";

#[test]
fn todays_choices_on_made_up_lists_are_as_written_down() {
    let mut moved = Vec::new();
    for s in made_up() {
        let (first, _) = taken(&s);
        if first != s.today {
            let known = if s.today == s.should { "right today" } else { "KNOWN WRONG TODAY" };
            moved.push(format!("{} ({}; {known}): takes {first}, written down {}, should be {}", s.query, s.why, s.today, s.should));
        }
    }
    assert!(moved.is_empty(), "{MOVED}:\n{}", moved.join("\n"));
}

#[test]
fn todays_choices_on_further_made_up_lists_are_as_written_down() {
    let mut moved = Vec::new();
    for s in further_made_up() {
        let (first, _) = taken(&s);
        if first != s.today {
            let known = if s.today == s.should { "right today" } else { "KNOWN WRONG TODAY" };
            moved.push(format!("{} ({}; {known}): takes {first}, written down {}, should be {}", s.query, s.why, s.today, s.should));
        }
    }
    assert!(moved.is_empty(), "{MOVED}:\n{}", moved.join("\n"));
}

#[test]
fn todays_choices_on_audit_guard_cases_are_as_written_down() {
    let mut moved = Vec::new();
    for s in audit_guard_cases() {
        let (first, _) = taken(&s);
        if first != s.today {
            let known = if s.today == s.should { "right today" } else { "KNOWN WRONG TODAY" };
            moved.push(format!("{} ({}; {known}): takes {first}, written down {}, should be {}", s.query, s.why, s.today, s.should));
        }
    }
    assert!(moved.is_empty(), "{MOVED}:\n{}", moved.join("\n"));
}

/// P2-B: search deduplication (`same_recording`) must not fold different editions into
/// one another (Mono vs Stereo, Single Version vs Album Version).
#[test]
fn search_does_not_fold_different_editions_into_one() {
    use crate::api::Track;
    let rec = |name: &str| Track { uri: "spotify:track:ed00000000000000000001".into(), name: name.into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() };
    let up = |name: &str| Track { uri: "youtube:edUpload001".into(), name: name.into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() };
    assert!(!super::same_recording(&rec("Harbor - Mono"), &up("Harbor (Stereo)")));
    assert!(!super::same_recording(&rec("Harbor - Single Version"), &up("Harbor (Album Version)")));
}

/// The recorded lists replayed three ways after the narrowed fixes: (as recorded,
/// YouTube Music silent, expected record removed from YouTube Music's `songs`).
/// Every choice right at c327c3f stayed right or improved; zero regressions.
const RECORDED_THREE_WAY: [(&str, &str, &str); 12] = [
    ("BSTsnWoslP4", "0TF3hFevWE8", "0TF3hFevWE8"),
    ("BSTsnWoslP4", "0TF3hFevWE8", "0TF3hFevWE8"),
    ("TxcmdhjmnEE", "r7qovpFAGrQ", "WlaNZwaqpkQ"),
    ("TxcmdhjmnEE", "r7qovpFAGrQ", "WlaNZwaqpkQ"),
    ("xUNqsfFUwhY", "xUNqsfFUwhY", "xUNqsfFUwhY"),
    ("xUNqsfFUwhY", "xUNqsfFUwhY", "xUNqsfFUwhY"),
    ("YLp2cW7ICCU", "6JCfWVV3SX0", "6JCfWVV3SX0"),
    ("YLp2cW7ICCU", "GIKehChI__k", "GIKehChI__k"),
    ("m9SMT5ipbxk", "ZRtdQ81jPUQ", "ZRtdQ81jPUQ"),
    // (His own video at the record's length, before either copy of the catalogue's: "m5".)
    ("Zi_XLOBDo_Y", "Zi_XLOBDo_Y", "Zi_XLOBDo_Y"),
    ("mM3Vmn4pdog", "PIFUWHvSixw", "PIFUWHvSixw"),
    ("mM3Vmn4pdog", "PIFUWHvSixw", "PIFUWHvSixw"),
];

#[test]
fn todays_choices_on_recorded_lists_three_ways_are_as_written_down() {
    let mut moved = Vec::new();
    for ((at, query, should, _), (exp_rec, exp_sil, exp_rem)) in RECORDED.iter().zip(RECORDED_THREE_WAY) {
        let (rec, _) = taken_recorded_way(*at, query, Replay::AsRecorded);
        let (sil, _) = taken_recorded_way(*at, query, Replay::YtmSilent);
        let (rem, _) = taken_recorded_way(*at, query, Replay::ExpectedRemoved(should));
        if rec != exp_rec {
            moved.push(format!("{query} [as recorded]: takes {rec}, written down {exp_rec}, should be {should}"));
        }
        if sil != exp_sil {
            moved.push(format!("{query} [ytm silent]: takes {sil}, written down {exp_sil}"));
        }
        if rem != exp_rem {
            moved.push(format!("{query} [expected removed]: takes {rem}, written down {exp_rem}"));
        }
    }
    assert!(moved.is_empty(), "{MOVED}:\n{}", moved.join("\n"));
}

#[test]
fn todays_choices_on_recorded_lists_are_as_written_down() {
    let mut moved = Vec::new();
    for (at, query, should, today) in RECORDED {
        let (first, _) = taken_recorded(at, query);
        if first != today {
            moved.push(format!("{query}: takes {first}, written down {today}, should be {should}"));
        }
    }
    assert!(moved.is_empty(), "{MOVED}:\n{}", moved.join("\n"));
}

/// The set is what the report says it is.
#[test]
fn the_set_is_as_large_as_the_report_says() {
    let made_up = made_up();
    let further = further_made_up();
    let audit = audit_guard_cases();
    let wrong = made_up.iter().filter(|s| s.should != s.today).count();
    let wrong_further = further.iter().filter(|s| s.should != s.today).count();
    let wrong_audit = audit.iter().filter(|s| s.should != s.today).count();
    let wrong_recorded = RECORDED.iter().filter(|r| r.2 != r.3).count();
    assert_eq!((made_up.len(), wrong, RECORDED.len(), wrong_recorded, further.len(), wrong_further, audit.len(), wrong_audit), (67, 16, 12, 0, 56, 0, 23, 0), "made up, recorded, further made up, audit guard cases");
}

/// The "Wrong version" window beside the automatic choice, for one recorded song: the
/// window searches by the tidied title and shows YouTube's own order; the matcher now
/// strips edition-only dash tails so both official uploads score and the label's record
/// leads.
#[test]
fn the_window_and_the_matcher_ask_by_different_words() {
    use crate::api::Track;
    let song = Track { uri: "spotify:track:madeup0000000000000001".into(), name: "Bohemian Rhapsody - Remastered 2011".into(), artists: "Queen".into(), duration_ms: 354_000, ..Default::default() };
    assert_eq!(crate::versions::release_of(&song).query(), "Queen Bohemian Rhapsody");
    let Some(super::Source::Match(query, secs, ..)) = super::source_for(&song, true) else { panic!("not matched by search") };
    assert_eq!((query.as_str(), secs), ("Queen - Bohemian Rhapsody - Remastered 2011", 354));
    // YouTube's uploads stand in the window as YouTube ranked them: the official one first.
    let uploads: Vec<Track> = recorded()[0]["web"].as_array().unwrap().iter().map(|r| Track { uri: format!("youtube:{}", r[0].as_str().unwrap()), name: r[1].as_str().unwrap().into(), ..Default::default() }).collect();
    let shown = crate::versions::merge(&song, None, uploads, Vec::new(), Vec::new(), true);
    assert!(shown[0].current && shown[1].track.uri == "youtube:fJ9rUzIMcZQ", "{}", shown[1].track.uri);
    // Both official uploads now score, and the label's own record outscores the video.
    let video = super::fit_of("Queen", "Bohemian Rhapsody - Remastered 2011", 354, "Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official", 360.0, 2.1e9).expect("official video fits");
    let record = super::fit_of("Queen", "Bohemian Rhapsody - Remastered 2011", 354, "Bohemian Rhapsody", "Queen - Topic", 355.0, 2.7e9).expect("label record fits");
    assert!(record > video, "{record} against {video}");
}

/// A match made while YouTube Music gave no answer is kept for the month like any
/// other; only a blind guess is not.
#[test]
fn a_match_made_without_youtube_music_is_kept_for_the_month() {
    let half = made_up().into_iter().find(|s| s.kind == "time of the decision" && s.songs.is_empty()).unwrap();
    assert_eq!(taken(&half), ("w0".to_owned(), true));
    // "Heroes" - 2017 Remaster now matches the album record and is kept for the month.
    assert_eq!(taken_recorded(3, RECORDED[6].1), ("YLp2cW7ICCU".to_owned(), true));
    // A song where nothing fits (unfixed non-edition dash) is still a blind guess, never kept.
    let blind = made_up().into_iter().find(|s| s.query.contains("From \"Dust\"")).unwrap();
    assert!(!taken(&blind).1);
}

/// Closed-list edition stripping: edition-only dash tails are stripped; real dashes,
/// edition words inside the title, other recordings, and compound "- Live - Remaster"
/// tails stay whole.
#[test]
fn edition_dash_closed_list_strips_only_editions() {
    for (raw, want_base, want_ed) in [
        ("Bohemian Rhapsody - Remastered 2011", "Bohemian Rhapsody", Some("Remastered 2011")),
        ("\"Heroes\" - 2017 Remaster", "\"Heroes\"", Some("2017 Remaster")),
        ("Glass - Remastered", "Glass", Some("Remastered")),
        ("Glass - Mono", "Glass", Some("Mono")),
        ("Glass - Stereo Mix", "Glass", Some("Stereo Mix")),
        ("Glass - 2009 Digital Remaster", "Glass", Some("2009 Digital Remaster")),
        ("Glass - Album Version", "Glass", Some("Album Version")),
        ("Glass - Single Version", "Glass", Some("Single Version")),
        ("Alpha - Omega - Remastered 2011", "Alpha - Omega", Some("Remastered 2011")),
        ("Glass - Mono - Remastered 2009", "Glass", Some("Mono - Remastered 2009")),
        ("Piano Man - Remastered 2011", "Piano Man", Some("Remastered 2011")),
        ("Glass – 2011 Remaster", "Glass", Some("2011 Remaster")),
        ("Glass — Stereo Mix", "Glass", Some("Stereo Mix")),
    ] {
        assert_eq!(super::split_edition(raw), (want_base, want_ed), "{raw}");
    }
    for kept in [
        "Glass - Live",
        "Glass - Live at Red Hall",
        "Glass - Live Remastered",
        "Harbor Light - Live - 2011 Remaster",
        "Harbor Light - Acoustic - 2011 Remaster",
        "Harbor Light - Kilo Remix - 2011 Remaster",
        "Harbor Light (Live) - 2011 Remaster",
        "Glass - Acoustic",
        "Glass - Remix",
        "Glass - 2019 Mix",
        "Glass - Club Mix",
        "Glass - Radio Edit",
        "Glass - Instrumental",
        "Glass - Demo",
        "Glass - Sped Up",
        "Glass - Nova's Version",
        "Glass - 2011 Version",
        "Glass - Clean Version",
        "Glass - From \"Dust\"",
        "Part One - The Fall",
        "Odyssey - 2001",
        "Remastered",
        "Mono",
        "Stereo Hearts",
        "Spider-Man",
        "夜明け - ライブ",
    ] {
        assert_eq!(super::split_edition(kept), (kept, None), "must stay whole: {kept}");
    }
}

/// Official upload hierarchy: Topic exact studio (+0.25) > own/<Artist> Official exact
/// bare title (+0.20) > Official Audio / own channel (+0.10) > fan upload (+0.00).
#[test]
fn official_upload_hierarchy_and_channel_recognition() {
    let label = super::fit_of("Nova Kade", "Glass", 200, "Glass", "Nova Kade - Topic", 200.0, 10_000.0).unwrap();
    let own_bare = super::fit_of("Nova Kade", "Glass", 200, "Glass", "Nova Kade", 200.0, 10_000.0).unwrap();
    let off_bare = super::fit_of("Nova Kade", "Glass", 200, "Glass", "Nova Kade Official", 200.0, 10_000.0).unwrap();
    let off_audio = super::fit_of("Nova Kade", "Glass", 200, "Nova Kade - Glass (Official Audio)", "Nova Kade", 200.0, 10_000.0).unwrap();
    let fan_bare_huge = super::fit_of("Nova Kade", "Glass", 200, "Glass (Nova Kade)", "Vinyl Nights", 200.0, 500_000_000.0).unwrap();
    assert!(label > own_bare + 0.04, "{label} vs {own_bare}");
    assert!((own_bare - off_bare).abs() < 0.001, "{own_bare} vs {off_bare}");
    assert!(own_bare > off_audio + 0.09, "{own_bare} vs {off_audio}");
    assert!(off_audio > fan_bare_huge, "{off_audio} vs {fan_bare_huge}");
    assert!(label > fan_bare_huge + 0.15, "{label} vs {fan_bare_huge}");
    // Single-letter key from symbol-only artist ("¥$" -> "s") must not grant own-channel bonus to channel "S".
    let sym_exact = super::fit_of("¥$", "BURN", 111, "BURN", "¥$", 111.0, 10_000.0).unwrap();
    let sym_s = super::fit_of("¥$", "BURN", 111, "BURN", "S", 111.0, 10_000.0).unwrap();
    assert!(sym_exact > sym_s + 0.15, "{sym_exact} vs {sym_s}");
    // Artist whose own name ends in "Music" keeps own-channel credit on "<Artist> Official",
    // while unspaced fan handles like "<Artist>Music" do not earn own-channel credit (N7).
    let music_artist = super::fit_of("Nova Kade Music", "Glass", 200, "Glass", "Nova Kade Music Official", 200.0, 10_000.0).unwrap();
    let music_artist_fan = super::fit_of("Nova Kade Music", "Glass", 200, "Glass", "Vinyl Nights", 200.0, 10_000.0).unwrap();
    assert!(music_artist > music_artist_fan + 0.15, "{music_artist} vs {music_artist_fan}");
    let unspaced_fan = super::fit_of("Nova Kade", "Glass", 200, "Glass", "NovaKadeMusic", 200.0, 10_000.0).unwrap();
    assert!(own_bare > unspaced_fan + 0.15, "{own_bare} vs {unspaced_fan}");
}

/// Hand-picked versions (`.pick`) never change even when the new matcher picks a
/// different upload for the same song.
#[test]
fn hand_picked_version_never_changes_when_matcher_improves() {
    let _lock = crate::limits::tests::lock();
    crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
    let _ = std::fs::create_dir_all(super::bank());
    let key = "sp-handpicktwofix2";
    let query = "Queen - Bohemian Rhapsody - Remastered 2011";
    let base = super::bank().join(key);
    std::fs::write(base.with_extension("audio"), "listener pick").unwrap();
    std::fs::write(base.with_extension("ok"), "").unwrap();
    std::fs::write(base.with_extension("id"), "vDHZzfY5A2o").unwrap();
    std::fs::write(base.with_extension("q"), format!("m3 {query}")).unwrap();
    std::fs::write(base.with_extension("pick"), "vDHZzfY5A2o").unwrap();
    super::banked(|set| set.insert(key.to_owned()));
    super::recheck_now(key, query, 354, Unknown, &format!("{} {query}", super::MATCHER));
    assert_eq!(std::fs::read_to_string(base.with_extension("audio")).ok().as_deref(), Some("listener pick"));
    assert_eq!(std::fs::read_to_string(base.with_extension("pick")).ok().as_deref(), Some("vDHZzfY5A2o"));
    assert!(!base.with_extension("stale").exists());
    for ext in ["audio", "ok", "id", "q", "pick"] {
        let _ = std::fs::remove_file(base.with_extension(ext));
    }
    super::banked(|set| set.remove(key));
}

/// "Billie Jean" as YouTube answered for it: with music videos on, its official video, 2 s
/// longer than the record; with them off the studio record, however the song is marked
/// and whether or not YouTube Music answers. The video is still there to pick by hand.
#[test]
fn billie_jean_is_its_video_or_its_record_by_the_music_videos_switch() {
    use super::tests_web::with_videos;
    const VIDEO: &str = "Zi_XLOBDo_Y";
    const MASTER: &str = "Kr4EQDVETuA";
    let query = "Michael Jackson - Billie Jean";
    for way in [Replay::AsRecorded, Replay::YtmSilent] {
        assert_eq!(with_videos(true, || taken_recorded_way(5, query, way).0), VIDEO);
        assert_eq!(with_videos(false, || taken_recorded_way(5, query, way).0), MASTER);
    }
    let web = || vec![video(VIDEO, "Michael Jackson - Billie Jean (Official Video)", "Michael Jackson", "4:56", "2,418,878,210 views"), video("fanLyricsBJ", "Billie Jean - Michael Jackson (Lyrics)", "Uploader 39", "4:55", "65,774,742 views")];
    let songs = || Some(vec![record(MASTER, "Billie Jean", "Michael Jackson • Thriller • 4:55", "3.5B plays", false)]);
    for mark in [Unknown, Clean] {
        let on = with_videos(true, || matched_kept(query, 294, web(), songs(), mark).0);
        assert_eq!(on[..2], [VIDEO, MASTER], "{mark:?}");
        let off = with_videos(false, || matched_kept(query, 294, web(), songs(), mark).0);
        assert_eq!(off.first().map(String::as_str), Some(MASTER), "{mark:?}: {off:?}");
        assert!(off.iter().any(|id| id == VIDEO), "{mark:?}: the video can't be picked: {off:?}");
    }
    // Without a studio record, the official video still comes before a fan's copy.
    let alone = with_videos(false, || matched_kept(query, 294, web(), None, Unknown).0);
    assert_eq!(alone.first().map(String::as_str), Some(VIDEO), "{alone:?}");
}

/// With music videos off: an official audio or visualizer first, then the record, where
/// an explicit song's says it is explicit, then the video.
#[test]
fn with_music_videos_off_the_record_comes_after_a_still_and_before_the_video() {
    use super::tests_web::with_videos;
    let still = || video("offStill001", "Nova Kade - Glass (Official Visualizer)", "Nova Kade", "3:20", "1,000 views");
    let mv = || video("offVideo001", "Nova Kade - Glass (Official Video)", "NovaKadeVEVO", "3:21", "900,000,000 views");
    let release = |id: &str, explicit| record(id, "Glass", "Nova Kade • Album • 3:20", "1K plays", explicit);
    let first = |on, web: Vec<Value>, songs: Vec<Value>, mark| with_videos(on, || matched_kept("Nova Kade - Glass", 200, web, Some(songs), mark).0).remove(0);
    for on in [true, false] {
        // The still, over a censored record and the video alike.
        assert_eq!(first(on, vec![mv(), still()], vec![release("offClean001", false)], Explicit), "offStill001", "{on}");
        // Known to be explicit, and the record isn't: the video, as the song was made.
        assert_eq!(first(on, vec![mv()], vec![release("offClean001", false)], Explicit), "offVideo001", "{on}");
    }
    // The record that says it is explicit, over its clean twin and the video.
    let both = || vec![release("offClean001", false), release("offMade0001", true)];
    for (on, want) in [(true, "offVideo001"), (false, "offMade0001")] {
        assert_eq!(first(on, vec![mv()], both(), Explicit), want);
        assert_eq!(first(on, vec![mv()], both(), Unknown), want);
    }
    // A record 5 s off the length asked for is still the record.
    let longer = || vec![record("offLonger01", "Glass", "Nova Kade • Album • 3:25", "1K plays", false)];
    assert_eq!(first(false, vec![mv()], longer(), Unknown), "offLonger01");
    assert_eq!(first(true, vec![mv()], longer(), Unknown), "offVideo001");
}

/// The switch is Settings' own, a match for one way is never handed back for the other,
/// and a song here is looked at again once it is switched.
#[test]
fn matches_are_kept_apart_by_the_music_videos_switch() {
    use super::tests_web::with_videos;
    let names = |on| with_videos(on, || (super::match_name("Nova Kade - Glass", 200, Unknown), super::looked_up_by("Nova Kade - Glass")));
    assert_eq!(names(true), ("match6 unknown Nova Kade - Glass 200".to_owned(), "m5 Nova Kade - Glass".to_owned()));
    let (on, off) = (names(true), names(false));
    assert!(on.0 != off.0 && on.1 != off.1, "{on:?} {off:?}");
    assert_eq!(super::music_videos_on(), crate::config::load().video);
    // An imported song's upload goes by it too (see `best_upload`).
    let upload = |id: &str, name: &str| crate::api::Track { uri: format!("youtube:{id}"), name: name.into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() };
    let all = [upload("bestVideo01", "Nova Kade - Glass (Official Video)"), upload("bestCopy001", "Glass"), upload("bestStill01", "Glass (Official Audio)")];
    let best = |on, n: usize| with_videos(on, || super::best_upload("Nova Kade", "Glass", all[..n].iter()).unwrap().uri.clone());
    assert_eq!((best(true, 2), best(false, 2)), ("youtube:bestVideo01".into(), "youtube:bestCopy001".into()));
    assert_eq!((best(true, 3), best(false, 3)), ("youtube:bestStill01".into(), "youtube:bestStill01".into()));
}

/// An imported song's upload (see `best_upload`) with music videos off: the artist's
/// still, the catalogue's copy, their video, and only then a fan's, in whatever order
/// YouTube lists them. With them on the video is before the catalogue's copy.
#[test]
fn an_imported_songs_official_video_comes_before_a_fans_upload() {
    use super::tests_web::with_videos;
    let upload = |id: &str, name: &str, by: &str| crate::api::Track { uri: format!("youtube:{id}"), name: name.into(), artists: by.into(), duration_ms: 200_000, ..Default::default() };
    let still = upload("rankStill01", "Nova Kade - Glass (Official Audio)", "Nova Kade");
    let theirs = upload("rankVideo01", "Nova Kade - Glass (Official Video)", "NovaKadeVEVO");
    let copies = [upload("rankTopic01", "Glass", "Nova Kade - Topic"), upload("rankArtTr1", "Glass (feat. Mia Rowe)", "Nova Kade"), upload("rankRemas1", "Glass - Remastered 2011", "Nova Kade - Topic")];
    // A fan's, called what it may be; another artist's record; and what of the artist's isn't the song.
    let others = [
        upload("rankFan0001", "Nova Kade - Glass (Lyrics)", "RandomFanUploads"),
        upload("rankFan0002", "Nova Kade - Glass (Official Audio)", "Nova Kade Fans"),
        upload("rankFan0003", "Glass", "RandomFanUploads"),
        upload("rankCover01", "Glass (Nova Kade)", "Mia Rowe - Topic"),
        upload("rankLonger1", "Glass Houses", "Nova Kade - Topic"),
        upload("rankTrailer", "Nova Kade - Glass (Official Trailer)", "Nova Kade"),
    ];
    let first = |on, a: &crate::api::Track, b: &crate::api::Track| {
        let both = |list: [&crate::api::Track; 2]| with_videos(on, || super::best_upload("Nova Kade", "Glass", list.into_iter()).unwrap().uri.clone());
        let (one, other) = (both([a, b]), both([b, a]));
        assert_eq!(one, other, "{} and {}, music videos {on}: by the order they came", a.uri, b.uri);
        one
    };
    for other in &others {
        for on in [true, false] {
            assert_eq!(first(on, &theirs, other), theirs.uri, "{}, music videos {on}", other.uri);
            assert_eq!(first(on, &still, other), still.uri, "{}, music videos {on}", other.uri);
        }
        for copy in &copies {
            assert_eq!(first(false, copy, other), copy.uri, "{}", other.uri);
        }
    }
    for copy in &copies {
        assert_eq!((first(true, &theirs, copy), first(false, &theirs, copy)), (theirs.uri.clone(), copy.uri.clone()));
        assert_eq!((first(true, &still, copy), first(false, &still, copy)), (still.uri.clone(), still.uri.clone()));
    }
    // So it is for a song played by name (see `searched`).
    let web = || vec![video("offFan00001", "Nova Kade - Glass (Lyrics)", "RandomFanUploads", "3:20", "900,000,000 views"), video("offVideo001", "Nova Kade - Glass (Official Video)", "NovaKadeVEVO", "3:21", "1,000 views")];
    let longer = || record("offLonger01", "Glass", "Nova Kade • Album • 3:25", "1K plays", false);
    let ranked = |songs| with_videos(false, || matched_kept("Nova Kade - Glass", 200, web(), Some(songs), Unknown).0);
    assert_eq!(ranked(vec![longer()]), ["offLonger01", "offVideo001", "offFan00001"]);
    assert_eq!(ranked(vec![]), ["offVideo001", "offFan00001"]);
}

/// Prints the report's table (run by hand: `--ignored --nocapture`).
#[test]
#[ignore]
fn table_for_the_report() {
    let said = |s: &Song, by: &str| {
        let Ok(at) = by[1..].parse::<usize>() else { return "none of them".to_owned() };
        let (title, who, length, _) = if by.starts_with('w') { s.web[at] } else { s.songs[at] };
        format!("{title} / {who} / {length}{}", if by.starts_with('s') { " (record)" } else { "" })
    };
    println!("=== RECORDED 3-WAY (real, 2026-12-20) ===");
    for (at, query, should, _) in RECORDED {
        let (as_rec, k_rec) = taken_recorded_way(at, query, Replay::AsRecorded);
        let (silent, k_sil) = taken_recorded_way(at, query, Replay::YtmSilent);
        let (removed, k_rem) = taken_recorded_way(at, query, Replay::ExpectedRemoved(should));
        println!("R3| {query} | rec={as_rec}({k_rec}) | silent={silent}({k_sil}) | removed={removed}({k_rem}) | should={should}");
    }
    println!("=== AUDIT GUARD CASES (23) ===");
    for s in audit_guard_cases() {
        let (first, kept) = taken(&s);
        println!("A| {} | {} | {} | {} | {} | kept={kept} | {}", s.kind, s.query, said(&s, &first), said(&s, s.should), if first == s.should { "right" } else { "**wrong**" }, s.why);
    }
    println!("=== ORIGINAL MADE-UP (67) ===");
    for s in made_up() {
        let (first, _) = taken(&s);
        println!("M| {} | {} | {} | {} | {} | {} |", s.kind, s.query, said(&s, &first), said(&s, s.should), if first == s.should { "right" } else { "**wrong**" }, s.why);
    }
    println!("=== FURTHER MADE-UP (56) ===");
    for s in further_made_up() {
        let (first, _) = taken(&s);
        println!("F| {} | {} | {} | {} | {} | {} |", s.kind, s.query, said(&s, &first), said(&s, s.should), if first == s.should { "right" } else { "**wrong**" }, s.why);
    }
}

/// Regression guards for the three general mechanisms exposed by the 300-song corpus:
/// 1) Clean queries with an unbadged artist-channel Web art track and no YTM clean twin
///    must not pick the YTM `[E]` record or an "(Explicit)" Web video.
/// 2) `is_exact_song_title` must treat dash-vs-bracket non-edition qualifiers as
///    equivalent ("Song - 2021 Mix" == "Song (2021 Mix)") and recognize bilingual
///    `<non-Latin> - <Latin transliteration>` Topic titles without loosening wrong-song
///    or non-Latin live guards.
/// 3) `brackets_clean` must allow film/soundtrack provenance tags ("(From \"...\" Soundtrack)"),
///    reject conflicting Mono/Stereo tags, and give an exact-title live Topic record a
///    partial provenance credit that still loses to every official/edition studio upload
///    but beats a much smaller fan upload omitting "(Live)".
#[test]
fn corpus_general_mechanisms_hold() {
    // 1a. Missing-YTM-twin Clean [E] penalty via distinct artist-channel Web art track.
    let web_clean = vec![
        video("clWeb000001", "Glass", "Nova Kade", "3:20", "2,000,000 views"),
        video("clWeb000002", "Nova Kade - Glass (Official Video)", "Nova Kade", "4:10", "200,000,000 views"),
    ];
    let songs_exp_only = vec![record("clSng000001", "Glass", "Nova Kade • Album • 3:20", "500M plays", true)];
    let (ids_clean, _) = matched_kept("Nova Kade - Glass", 200, web_clean.clone(), Some(songs_exp_only.clone()), Clean);
    assert_eq!(ids_clean.first().map(String::as_str), Some("clWeb000001"), "clean query should pick unbadged Web art track over YTM [E]");
    let (ids_exp, _) = matched_kept("Nova Kade - Glass", 200, web_clean.clone(), Some(songs_exp_only.clone()), Explicit);
    assert_eq!(ids_exp.first().map(String::as_str), Some("clSng000001"), "explicit query still picks YTM [E]");
    let (ids_unk, _) = matched_kept("Nova Kade - Glass", 200, web_clean, Some(songs_exp_only.clone()), Unknown);
    assert_eq!(ids_unk.first().map(String::as_str), Some("clSng000001"), "unknown query still picks YTM [E]");
    // Without a distinct artist-channel art track on Web, YTM [E] still beats a fan upload.
    let web_fan_only = vec![video("clFan000001", "Nova Kade - Glass (Lyrics)", "Fan Lyrics", "3:20", "10,000,000 views")];
    let (ids_fan, _) = matched_kept("Nova Kade - Glass", 200, web_fan_only, Some(songs_exp_only), Clean);
    assert_eq!(ids_fan.first().map(String::as_str), Some("clSng000001"), "without Web art track, YTM [E] still beats fan lyrics");

    // 1b. Clean query with soundtrack provenance bracket on YTM beats Web "(Explicit)" video.
    let web_exp_vid = vec![video("clExpVid001", "Nova Kade - Glass (Official Video) (Explicit)", "Nova Kade", "3:22", "50,000,000 views")];
    let songs_ost = vec![
        record("clOstExp001", "Glass", "Nova Kade • Album • 3:20", "900M plays", true),
        record("clOstCln001", "Glass (From \"Dust\" Soundtrack)", "Nova Kade • Hits • 3:20", "900M plays", false),
    ];
    let (ids_ost, _) = matched_kept("Nova Kade - Glass", 200, web_exp_vid, Some(songs_ost), Clean);
    assert_eq!(ids_ost.first().map(String::as_str), Some("clOstCln001"), "clean soundtrack Topic record beats Explicit video and [E] twin");

    // 2a. Dash-vs-bracket non-edition qualifiers ("- 2021 Mix", "- Single Edit", "- B-side").
    let web_mv = vec![video("mxMv0000001", "Nova Kade - Long Way Home (Official Music Video) [Remastered 2015]", "Nova Kade", "3:20", "150,000,000 views")];
    let songs_mix = vec![record("mxSng000001", "Long Way Home (2021 Mix)", "Nova Kade • Long Way Home (2021 Mix) • 3:21", "400M plays", false)];
    let (ids_mix, _) = matched_kept("Nova Kade - Long Way Home - 2021 Mix", 200, web_mv, Some(songs_mix), Unknown);
    assert_eq!(ids_mix.first().map(String::as_str), Some("mxSng000001"), "YTM (2021 Mix) beats Web 2015 Remaster MV for '- 2021 Mix'");
    // Wrong-song guard still holds.
    let nothing = vec![video("mxWeb999999", "Weather at noon", "Uploader", "0:31", "12 views")];
    let songs_wrong = vec![
        record("mxWrg000001", "Glass House", "Nova Kade • Album • 3:20", "900M plays", false),
        record("mxRgt000001", "Glass", "Nova Kade • Album • 3:20", "1M plays", false),
    ];
    let (ids_ws, _) = matched_kept("Nova Kade - Glass", 200, nothing, Some(songs_wrong), Unknown);
    assert_eq!(ids_ws.first().map(String::as_str), Some("mxRgt000001"), "longer different song stays behind exact title");

    // 2b. Bilingual non-Latin + Latin transliteration Topic title beats Official MV, while
    // non-Latin live ("夜明け - ライブ") and non-studio Latin version tails ("- Off Vocal",
    // "- Short Ver.") do not earn exact-title Topic +0.25 (N4).
    let web_jp = vec![video("jpMv0000001", "青空バンド - 夜明け", "青空バンド Official", "3:23", "500,000,000 views")];
    let songs_jp = vec![record("jpSng000001", "夜明け - Yoake", "青空バンド • Album • 3:21", "600M plays", false)];
    let (ids_jp, _) = matched_kept("青空バンド - 夜明け", 200, web_jp, Some(songs_jp), Unknown);
    assert_eq!(ids_jp.first().map(String::as_str), Some("jpMv0000001"), "the band's own video at the record's length comes first");
    let longer = vec![video("jpMv0000001", "青空バンド - 夜明け", "青空バンド Official", "3:33", "500,000,000 views")];
    let songs_jp = vec![record("jpSng000001", "夜明け - Yoake", "青空バンド • Album • 3:21", "600M plays", false)];
    let (ids_jp, _) = matched_kept("青空バンド - 夜明け", 200, longer, Some(songs_jp), Unknown);
    assert_eq!(ids_jp.first().map(String::as_str), Some("jpSng000001"), "bilingual CJK - Latin Topic record beats a longer Official MV");
    let web_jp_own = vec![video("jpOwn000001", "夜明け", "青空バンド Official", "3:20", "5,000,000 views")];
    for bad_tail in ["夜明け - ライブ", "夜明け - Off Vocal", "夜明け - Short Ver.", "夜明け - Game Size", "夜明け - Anime Size", "夜明け - Without Vocals"] {
        let songs_bad = vec![record("jpBad000001", bad_tail, "青空バンド • Album • 3:20", "50,000,000 plays", false)];
        let (ids_bad, _) = matched_kept("青空バンド - 夜明け", 200, web_jp_own.clone(), Some(songs_bad), Unknown);
        assert_eq!(ids_bad.first().map(String::as_str), Some("jpOwn000001"), "bad bilingual tail must not beat official bare upload: {bad_tail}");
    }

    // 3a. Conflicting Mono/Stereo brackets do not earn bare-title or Topic studio bonuses.
    let web_mono_vs_stereo = vec![
        video("msOff000001", "Nova Kade - Glass (Official Audio)", "Nova Kade", "3:20", "20,000,000 views"),
        video("msStr000001", "Glass (Stereo Mix)", "Nova Kade", "3:21", "500,000 views"),
    ];
    let (ids_ms, _) = matched_kept("Nova Kade - Glass - Mono", 200, web_mono_vs_stereo, None, Unknown);
    assert_eq!(ids_ms.first().map(String::as_str), Some("msOff000001"), "Mono query must not prefer (Stereo Mix) over Official Audio");

    // 3b. N1: Live Topic record never beats a studio candidate (even a 2K-view fan studio
    // upload), earns +0.14 only when no studio candidate exists at all, and earns full +0.25
    // when the query itself asks for live.
    let web_fan_studio = vec![video("lvFan000001", "Harbor (Nova Kade)", "Vinyl Nights", "3:20", "2,000 views")];
    let songs_live = vec![record("lvSng000001", "Harbor (Live)", "Nova Kade • Live • 3:20", "50M plays", false)];
    let (ids_h1, _) = matched_kept("Nova Kade - Harbor", 200, web_fan_studio, Some(songs_live.clone()), Unknown);
    assert_eq!(ids_h1.first().map(String::as_str), Some("lvFan000001"), "N1: fan studio copy beats live Topic when studio is wanted");
    let web_fan_live = vec![video("lvCam000001", "Nova Kade - Harbor (Live)", "Fan Cam", "3:20", "500,000 views")];
    let (ids_all_live, _) = matched_kept("Nova Kade - Harbor", 200, web_fan_live, Some(songs_live), Unknown);
    assert_eq!(ids_all_live.first().map(String::as_str), Some("lvSng000001"), "N1: when no studio candidate exists, official live Topic beats fan live cam");
    let web_unpl_fan = vec![video("lvUnp000001", "The Man Who Sold The World - Nova Kade (Live)", "Fan Channel", "4:21", "1,000,000 views")];
    let songs_unpl = vec![record("lvUnpSng001", "The Man Who Sold The World (Live)", "Nova Kade • Unplugged • 4:22", "200M plays", false)];
    let (ids_want_live, _) = matched_kept("Nova Kade - The Man Who Sold The World (Live)", 261, web_unpl_fan, Some(songs_unpl), Unknown);
    assert_eq!(ids_want_live.first().map(String::as_str), Some("lvUnpSng001"), "N1: live query picks official live Topic record");

    // 4. N2: Exact-title check must not cut at " with " / " x ", so "Stay With Me" and
    // "Dancing With Myself" never count as exact titles "Stay" and "Dancing".
    for (want, longer, own_views) in [
        ("Stay", "Stay With Me", "5,000,000 views"),
        ("Dancing", "Dancing With Myself", "5,000,000 views"),
        ("Stay", "Stay With Me", "400,000 views"),
    ] {
        let web_own = vec![video("n2Own000001", want, "Nova Kade", "3:20", own_views)];
        let songs_long = vec![record("n2Sng000001", longer, "Nova Kade • Album • 3:20", "500M plays", false)];
        let (ids, _) = matched_kept(&format!("Nova Kade - {want}"), 200, web_own, Some(songs_long), Unknown);
        assert_eq!(ids.first().map(String::as_str), Some("n2Own000001"), "N2: own bare '{want}' beats Topic '{longer}'");
    }

    // 5. N3: Fan bare-title copy must beat the artist's own upload of a DIFFERENT longer
    // song containing the title ("One" vs "One More Time", "Hello" vs "Hello, Goodbye",
    // "Stay" vs "Stay With Me").
    for (want, longer) in [
        ("One", "Nova Kade - One More Time"),
        ("Hello", "Nova Kade - Hello, Goodbye"),
        ("Stay", "Nova Kade - Stay With Me"),
    ] {
        let web_n3 = vec![
            video("n3Fan000001", &format!("{want} (Nova Kade)"), "Vinyl Nights", "3:20", "2,000 views"),
            video("n3Own000001", longer, "Nova Kade", "3:20", "900,000,000 views"),
        ];
        let (ids, _) = matched_kept(&format!("Nova Kade - {want}"), 200, web_n3, None, Unknown);
        assert_eq!(ids.first().map(String::as_str), Some("n3Fan000001"), "N3: fan bare '{want}' beats artist's own '{longer}'");
    }

    // 6. N5: Off-length Topic re-recording (>3s off) trails exact-length artist bare art track.
    let web_studio_exact = vec![video("n5Art000001", "In Circles", "Nova Kade", "5:01", "38,000 views")];
    let songs_rerec = vec![record("n5Sng000001", "In Circles", "Nova Kade • Studio Session • 4:52", "300K plays", false)];
    let (ids_n5, _) = matched_kept("Nova Kade - In Circles", 298, web_studio_exact, Some(songs_rerec), Unknown);
    assert_eq!(ids_n5.first().map(String::as_str), Some("n5Art000001"), "N5: exact-length own bare art track beats 6s-off Topic re-recording");

    // 7. N9: Fan "(Official Video) (Explicit)" reupload must not receive explicit +0.10.
    let web_n9 = vec![
        video("n9Fan000001", "Nova Kade - Glass (Official Video) (Explicit)", "Random Reuploader", "3:20", "50,000,000 views"),
        video("n9Own000001", "Glass", "Nova Kade", "3:20", "5,000,000 views"),
    ];
    let (ids_n9, _) = matched_kept("Nova Kade - Glass", 200, web_n9, None, Explicit);
    assert_eq!(ids_n9.first().map(String::as_str), Some("n9Own000001"), "N9: own bare art track beats fan '(Official Video) (Explicit)' reupload");
}

/// R3-1: Official/MV/collab title formats outside "Artist - Song" must keep their
/// official/own-channel credit and beat fan copies, while strictly longer different
/// songs on the artist's own channel still lose to exact-title studio uploads.
#[test]
fn r3_1_official_title_formats_beat_fan_copies() {
    for (title, by) in [
        ("Nova Kade 'Glass' Official Video", "Nova Kade"),
        ("Nova Kade「Glass」Official MV", "Nova Kade"),
        ("【MV】Glass / Nova Kade", "Nova Kade"),
        ("Glass | Nova Kade (Official Video)", "Nova Kade"),
        ("NOVA KADE: GLASS (Official Audio)", "Nova Kade"),
        ("Nova Kade & Guest - Glass", "Nova Kade"),
    ] {
        let web = vec![
            video("r31Own00001", title, by, "3:20", "2,000,000 views"),
            video("r31Fan00001", "Nova Kade - Glass (Lyrics)", "Lyric Corner", "3:20", "10,000,000 views"),
        ];
        let (ids, _) = matched_kept("Nova Kade - Glass", 200, web, None, Unknown);
        assert_eq!(ids.first().map(String::as_str), Some("r31Own00001"), "R3-1: official upload '{title}' must beat fan lyrics");
    }
}

/// R3-2: A clean bare-title Web art track on a legacy "<Artist>Music" handle counts as
/// a clean web twin so YTM `[E]` does not win a clean request, while fan handles like
/// `TaylorSwiftMusic` still earn zero own-channel bonus, and off-length (>3 s) or
/// non-bare titles on `<Artist>Music` do not trigger clean-twin detection (R4-2).
#[test]
fn r3_2_legacy_music_handle_clean_web_twin() {
    let web = vec![video("r32Cln00001", "Glass", "NovaKadeMusic", "3:20", "15,000,000 views")];
    let songs = vec![record("r32Exp00001", "Glass", "Nova Kade • Album • 3:20", "500M plays", true)];
    let (ids, _) = matched_kept("Nova Kade - Glass", 200, web, Some(songs.clone()), Clean);
    assert_eq!(ids.first().map(String::as_str), Some("r32Cln00001"), "R3-2: clean <Artist>Music art track prevents YTM [E] from winning clean query");
    let fan_handle = super::fit_of("Taylor Swift", "Glass", 200, "Glass", "TaylorSwiftMusic", 200.0, 10_000.0).unwrap();
    let plain_fan = super::fit_of("Taylor Swift", "Glass", 200, "Glass (Taylor Swift)", "Vinyl Nights", 200.0, 10_000.0).unwrap();
    assert!((fan_handle - plain_fan).abs() < 0.001, "R3-2: TaylorSwiftMusic must not earn own-channel bonus ({fan_handle} vs {plain_fan})");
    // R4-2 pin (off <= 3.0): >3 s off on <Artist>Music must not trigger clean web_twin.
    let web_off = vec![video("r42Off00001", "Glass", "NovaKadeMusic", "3:26", "15,000,000 views")];
    let (ids_off, _) = matched_kept("Nova Kade - Glass", 200, web_off, Some(songs.clone()), Clean);
    assert_eq!(ids_off.first().map(String::as_str), Some("r32Exp00001"), "R4-2: off-length (>3 s) <Artist>Music upload must not trigger web_twin");
    // R4-2 pin (bare_exact): non-bare title on <Artist>Music must not trigger clean web_twin.
    let web_nonbare = vec![video("r42Non00001", "Nova Kade - Glass", "NovaKadeMusic", "3:20", "15,000,000 views")];
    let (ids_nb, _) = matched_kept("Nova Kade - Glass", 200, web_nonbare, Some(songs), Clean);
    assert_eq!(ids_nb.first().map(String::as_str), Some("r32Exp00001"), "R4-2: non-bare <Artist>Music upload must not trigger web_twin");
}

/// R3-5: A longer different song ("Harbor Lights", plain or Official Video) does not
/// count as a studio candidate of "Harbor" when gating the live Topic credit.
#[test]
fn r3_5_longer_different_song_does_not_block_live_topic_credit() {
    let songs = vec![record("r35Liv00001", "Harbor (Live)", "Nova Kade • Live • 3:20", "50M plays", false)];
    for other in ["Nova Kade - Harbor Lights", "Nova Kade - Harbor Lights (Official Video)"] {
        let web = vec![video("r35Oth00001", other, "Nova Kade", "3:20", "900,000,000 views")];
        let (ids, _) = matched_kept("Nova Kade - Harbor", 200, web, Some(songs.clone()), Unknown);
        assert_eq!(ids.first().map(String::as_str), Some("r35Liv00001"), "R3-5: '{other}' must not block live Topic credit");
    }
}

/// R4-1: Non-standard fan studio titles (colon, pipe, quotes, slash, collab) still count
/// as studio candidates of the same song and beat an unrequested live Topic record.
#[test]
fn r4_1_non_standard_fan_studio_titles_beat_live_topic() {
    let songs = vec![record("r41Liv00001", "Harbor (Live)", "Nova Kade • Live • 3:20", "50M plays", false)];
    for title in [
        "NOVA KADE: HARBOR",
        "Harbor | Nova Kade",
        "Nova Kade 'Harbor'",
        "Harbor / Nova Kade",
        "Nova Kade & Ren - Harbor",
    ] {
        let web = vec![video("r41Fan00001", title, "Vinyl Nights", "3:20", "2,000 views")];
        let (ids, _) = matched_kept("Nova Kade - Harbor", 200, web, Some(songs.clone()), Unknown);
        assert_eq!(ids.first().map(String::as_str), Some("r41Fan00001"), "R4-1: fan studio title '{title}' must beat unrequested live Topic");
    }
}
