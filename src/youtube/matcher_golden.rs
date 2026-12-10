//! The matcher's golden corpus: songs as their catalogue names them, the uploads
//! YouTube's search and the records YouTube Music's "Songs" answer with (made up here:
//! nothing is asked of anyone, see `tests_web::matched_kept`), and what `searched`
//! must make of each: which upload is the song's, in what order the others follow, and
//! whether the match is kept for the month.
//!
//! Three things it holds still:
//! - explicit against clean: of a record there both ways, the one the song's mark asks
//!   for; with no mark, the one as it was made;
//! - names written with and without their accents;
//! - a blind guess (nothing found fits, and what YouTube puts first is played) is
//!   never kept: nothing of it is there the next time the song is asked for.
//!
//! Every id here is made up (11 characters, as an upload's is).

use super::Mark;
use super::tests_web::{matched_kept, video};
use serde_json::{Value, json};

/// A row of YouTube Music's "Songs": title; "artists • album • length"; plays; the
/// explicit badge when marked.
fn record(id: &str, title: &str, artists: &str, length: &str, plays: &str, explicit: bool) -> Value {
    let column = |text: &str| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": text }] } } });
    let mut row = json!({ "playlistItemData": { "videoId": id }, "flexColumns": [column(title), column(&format!("{artists} • Album • {length}")), column(&format!("{plays} plays"))] });
    if explicit {
        row["badges"] = json!([{ "musicInlineBadgeRenderer": { "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" } } }]);
    }
    json!({ "musicResponsiveListItemRenderer": row })
}

/// One song of the corpus, and what its match must be.
struct Case {
    name: &'static str,
    /// "artists - title", as `source_for` words it.
    query: &'static str,
    secs: u32,
    mark: Mark,
    /// YouTube's search, in the order it answers.
    web: Vec<Value>,
    /// YouTube Music's "Songs" (`None`: it gave no answer).
    songs: Option<Vec<Value>>,
    /// The uploads matched, best first: all of them, in order.
    ids: &'static [&'static str],
    /// Whether the match is kept for the month.
    kept: bool,
}

/// Plays every case; what went wrong, each in a line (none: all as the corpus says).
fn wrong(cases: Vec<Case>) -> Vec<String> {
    let mut out = Vec::new();
    for c in cases {
        let rows = c.web.iter().filter_map(|v| v["videoRenderer"]["videoId"].as_str()).chain(c.songs.iter().flatten().filter_map(|v| v["musicResponsiveListItemRenderer"]["playlistItemData"]["videoId"].as_str()));
        for id in rows.chain(c.ids.iter().copied()) {
            assert_eq!(id.len(), 11, "{}: {id} is no upload's id", c.name);
        }
        let (ids, kept) = matched_kept(c.query, c.secs, c.web, c.songs, c.mark);
        if ids != c.ids {
            out.push(format!("{}: matched {ids:?}, not {:?}", c.name, c.ids));
        }
        if kept != c.kept {
            out.push(format!("{}: {} for the month", c.name, if kept { "kept" } else { "not kept" }));
        }
    }
    out
}

fn none_wrong(cases: Vec<Case>) {
    let wrong = wrong(cases);
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// "Rough Cut" by Nova Kade, 3:20, as YouTube Music has it both ways (the record as it
/// was made, badged, played far more; its cleaned-up twin of the same name and
/// length), and its video on YouTube, cut 21 s longer.
fn rough_cut(mark: Mark, name: &'static str, ids: &'static [&'static str]) -> Case {
    Case {
        name,
        query: "Nova Kade - Rough Cut",
        secs: 200,
        mark,
        web: vec![video("gcWebVideo1", "Nova Kade - Rough Cut (Official Video)", "Nova Kade", "3:41", "1,000,000 views")],
        songs: Some(vec![record("gcCleanTwn1", "Rough Cut", "Nova Kade", "3:20", "20K", false), record("gcExplicit1", "Rough Cut", "Nova Kade", "3:20", "900M", true)]),
        ids,
        kept: true,
    }
}

/// Explicit against clean: the record the song's mark asks for comes first, whichever
/// YouTube Music lists first and however much more the other is played; a cleaned-up
/// twin nobody asked for goes behind every other good upload; and a record there one
/// way only is simply the record, whatever the mark.
#[test]
fn explicit_and_clean_records_go_to_the_songs_that_ask_for_them() {
    none_wrong(vec![
        rough_cut(Mark::Explicit, "explicit wanted, both there", &["gcExplicit1", "gcWebVideo1", "gcCleanTwn1"]),
        rough_cut(Mark::Unknown, "not said, both there", &["gcExplicit1", "gcWebVideo1", "gcCleanTwn1"]),
        rough_cut(Mark::Clean, "clean wanted, both there", &["gcCleanTwn1", "gcExplicit1", "gcWebVideo1"]),
        Case {
            name: "clean wanted, only the explicit record there",
            query: "Nova Kade - Only Rough",
            secs: 200,
            mark: Mark::Clean,
            web: vec![video("gcWebVideo2", "Nova Kade - Only Rough (Official Video)", "Nova Kade", "3:41", "1,000,000 views")],
            songs: Some(vec![record("gcExplicit2", "Only Rough", "Nova Kade", "3:20", "900M", true)]),
            ids: &["gcExplicit2", "gcWebVideo2"],
            kept: true,
        },
        Case {
            name: "explicit wanted, only an unbadged record there",
            query: "Nova Kade - Only Plain",
            secs: 200,
            mark: Mark::Explicit,
            web: vec![video("gcWebVideo3", "Nova Kade - Only Plain (Official Video)", "Nova Kade", "3:41", "1,000,000 views")],
            songs: Some(vec![record("gcUnbadged3", "Only Plain", "Nova Kade", "3:20", "900M", false)]),
            ids: &["gcUnbadged3", "gcWebVideo3"],
            kept: true,
        },
        // YouTube Music not answering: among YouTube's uploads alone, one that says it
        // is cleaned up (in any of the words for it) goes behind the record.
        Case {
            name: "no records, uploads that say they are cleaned up",
            query: "Nova Kade - Said Clean",
            secs: 200,
            mark: Mark::Unknown,
            web: vec![
                video("gcSaidClean", "Nova Kade - Said Clean (Clean)", "Nova Kade", "3:20", "50,000,000 views"),
                video("gcRadioEdit", "Nova Kade - Said Clean (Radio Edit)", "Nova Kade", "3:20", "50,000,000 views"),
                video("gcOfficial4", "Nova Kade - Said Clean (Official Audio)", "Nova Kade", "3:20", "1,000,000 views"),
                video("gcCensored4", "Nova Kade - Said Clean (Censored)", "Nova Kade", "3:20", "50,000,000 views"),
            ],
            songs: None,
            ids: &["gcOfficial4", "gcSaidClean", "gcRadioEdit", "gcCensored4"],
            kept: true,
        },
        // A cover act's explicit record named as the song is no twin of the song's own:
        // the song's unbadged record is not marked down for it, and comes first.
        Case {
            name: "a cover act's explicit record is not the song's twin",
            query: "Nova Kade - Covered",
            secs: 200,
            mark: Mark::Unknown,
            web: vec![video("gcWebVideo5", "Nova Kade - Covered (Official Video)", "Nova Kade", "3:41", "1,000,000 views")],
            songs: Some(vec![record("gcCoverAct5", "Covered", "Some Cover Band", "3:20", "14K", true), record("gcOwnPlain5", "Covered", "Nova Kade", "3:20", "900M", false)]),
            ids: &["gcOwnPlain5", "gcWebVideo5", "gcCoverAct5"],
            kept: true,
        },
    ]);
}

/// An upload of the song under each spelling, the artist's alone differing.
fn spelt(name: &'static str, query: &'static str, secs: u32, length: &'static str, title: &'static str, by: &'static str) -> Case {
    Case {
        name,
        query,
        secs,
        mark: Mark::Unknown,
        // (First, an upload that is not the song: what a blind guess would play.)
        web: vec![video("gdNotSong01", "Top 10 Songs Of The Year", "Chart Channel", "9:59", "12 views"), video("gdTheSong01", title, by, length, "40,000,000 views")],
        songs: Some(Vec::new()),
        ids: &["gdTheSong01"],
        kept: true,
    }
}

/// An artist's name is the artist's with its accents or without, in capitals or not,
/// in the upload's title or as its channel; and a title written with the very accents
/// the song has is the title. Each is matched (never guessed at), and kept.
#[test]
fn names_match_with_their_accents_or_without() {
    none_wrong(vec![
        spelt("artist plainly, in capitals", "Rosalía - Malamente", 150, "2:30", "ROSALIA - MALAMENTE (Official Video)", "ROSALIA"),
        spelt("artist with her accent, in capitals", "Rosalía - Malamente", 150, "2:30", "ROSALÍA - MALAMENTE (Official Video)", "ROSALÍA"),
        spelt("the song plain, the upload accented", "Rosalia - Malamente", 150, "2:30", "ROSALÍA - MALAMENTE (Official Video)", "ROSALÍA"),
        spelt("umlauts dropped by the channel", "Mötley Crüe - Kickstart My Heart", 283, "4:43", "Motley Crue - Kickstart My Heart (Official Music Video)", "Motley Crue"),
        spelt("umlauts kept, the label's own channel", "Mötley Crüe - Kickstart My Heart", 283, "4:43", "Kickstart My Heart", "Mötley Crüe - Topic"),
        spelt("a slashed letter", "Mø - Final Song", 235, "3:55", "MØ - Final Song (Official Video)", "MØ"),
        spelt("title and artist accented alike", "Sigur Rós - Hoppípolla", 268, "4:28", "Sigur Rós - Hoppípolla", "Sigur Rós"),
        spelt("an accented title in capitals", "Rosalía - Despechá", 157, "2:37", "ROSALÍA - DESPECHÁ (Official Video)", "ROSALÍA"),
        spelt("an accented artist's VEVO channel", "Beyoncé - Halo", 261, "4:21", "Halo", "BeyoncéVEVO"),
    ]);
}

/// A song's title is the title with its accents or without, as its artist's name is
/// (see `search::name_key`): "Déjà Vu" put up as "Deja Vu", "Señorita" as "Senorita",
/// and an accent written as a letter and a mark of its own (as macOS and some uploads
/// write it) all name the song.
#[test]
#[ignore = "real bug, reported not fixed (QA wave 3): fit_of compares titles with lyrics::norm, which keeps accents (and drops a combining mark while keeping the letter under it), though artists are compared accent-blind; a title whose accents the upload writes differently fits nothing, so the song is a blind guess at YouTube's first result (here a chart video), never kept, searched for again on every play"]
fn titles_match_with_their_accents_or_without() {
    none_wrong(vec![
        spelt("title plainly", "Beyoncé - Déjà Vu", 240, "4:00", "Beyonce - Deja Vu (Official Audio)", "Beyonce"),
        spelt("the song plain, the upload accented", "Beyonce - Deja Vu", 240, "4:00", "Beyoncé - Déjà Vu (Official Audio)", "Beyoncé"),
        spelt("a one-word title plainly", "Shawn Mendes, Camila Cabello - Señorita", 191, "3:11", "Shawn Mendes, Camila Cabello - Senorita", "Shawn Mendes"),
        spelt("an accent as a mark of its own", "Shawn Mendes, Camila Cabello - Señorita", 191, "3:11", "Shawn Mendes, Camila Cabello - Sen\u{303}orita", "Shawn Mendes"),
    ]);
}

/// A song nothing found fits: what YouTube puts first, alone, and not kept.
fn guessed(name: &'static str, query: &'static str, mark: Mark, web: Vec<Value>, songs: Option<Vec<Value>>, first: &'static [&'static str]) -> Case {
    Case { name, query, secs: 200, mark, web, songs, ids: first, kept: false }
}

/// When nothing found fits the song, what YouTube puts first is played as a guess, that
/// one upload alone, and nothing of it is kept: not for any mark, not when the uploads
/// have the song's title by someone else, or the song itself at a length that is
/// another cut of it. Asked again, the song is searched for afresh, and an upload that
/// fits is then its match, kept, wherever in the answer it stands.
#[test]
fn a_blind_guess_is_never_kept_as_a_songs_match() {
    let others = || vec![video("gfOtherVid1", "Something Else Entirely", "Nobody", "9:59", "12 views"), video("gfOtherVid2", "Another Thing", "Nobody", "1:01", "3 views")];
    let mut cases: Vec<Case> = [Mark::Unknown, Mark::Clean, Mark::Explicit].into_iter().map(|mark| guessed("nothing like it", "Fallback Artist - Fallback Song", mark, others(), Some(Vec::new()), &["gfOtherVid1"])).collect();
    cases.extend([
        guessed("nothing like it, and YouTube Music not answering", "Fallback Artist - Unanswered Song", Mark::Unknown, others(), None, &["gfOtherVid1"]),
        // The title by somebody else, at other lengths: plenty of songs share a title.
        // (At the very length, to the second, it would be taken for the song.)
        guessed(
            "the title by someone else",
            "Fallback Artist - Burn",
            Mark::Unknown,
            vec![video("gfSameName1", "Burn", "Another Band", "4:10", "90,000,000 views"), video("gfSameName2", "Burn (Live)", "Third Band", "3:50", "2,000,000 views")],
            Some(vec![record("gfSameName3", "Ashes", "Another Band", "4:10", "90M", false)]),
            &["gfSameName1"],
        ),
        // The song by name, but an hour's loop of it and a minute's snippet: other cuts.
        guessed(
            "the song at lengths that are other cuts",
            "Fallback Artist - Long Song",
            Mark::Explicit,
            vec![video("gfHourLoop1", "Fallback Artist - Long Song (1 Hour Loop)", "Loops", "1:00:00", "5,000,000 views"), video("gfSnippet01", "Fallback Artist - Long Song", "Fallback Artist", "1:00", "5,000,000 views")],
            Some(Vec::new()),
            &["gfHourLoop1"],
        ),
    ]);
    none_wrong(cases);
    // The same songs asked for again: nothing of the guess is in the way, and the
    // upload that fits (last in the answer) is the match, kept.
    none_wrong(vec![
        Case {
            name: "guessed at before, now found",
            query: "Fallback Artist - Fallback Song",
            secs: 200,
            mark: Mark::Unknown,
            web: [others(), vec![video("gfTheSong01", "Fallback Artist - Fallback Song (Official Audio)", "Fallback Artist", "3:20", "5,000 views")]].concat(),
            songs: Some(Vec::new()),
            ids: &["gfTheSong01"],
            kept: true,
        },
        Case {
            name: "another cut guessed at before, the record now there",
            query: "Fallback Artist - Long Song",
            secs: 200,
            mark: Mark::Explicit,
            web: vec![video("gfHourLoop1", "Fallback Artist - Long Song (1 Hour Loop)", "Loops", "1:00:00", "5,000,000 views")],
            songs: Some(vec![record("gfRecord001", "Long Song", "Fallback Artist", "3:20", "5M", true)]),
            ids: &["gfRecord001"],
            kept: true,
        },
    ]);
}

/// The guess leaves nothing behind it at all: with the search it came from still kept
/// (as it is, for hours), the song asked for a second time is matched anew from that
/// same answer, a guess again, where a kept match would have been handed back
/// unlooked-at; and the file a match is kept in is never there in between.
#[test]
fn a_blind_guess_is_made_again_each_time_it_is_asked_for() {
    use super::tests_web::answering;
    let query = "Fallback Artist - Twice Guessed";
    let web = vec![video("gfTwiceVid1", "Something Else Entirely", "Nobody", "9:59", "12 views"), video("gfTwiceVid2", "Another Thing", "Nobody", "1:01", "3 views")];
    answering(web, Some(Vec::new()), || {
        let kept = super::kept_file(&super::match_name(query, 200, Mark::Unknown));
        for go in 1..=2 {
            assert_eq!(super::searched(query, 200, Mark::Unknown), ["gfTwiceVid1"], "go {go}");
            assert!(!kept.exists(), "go {go}: the guess was kept");
        }
        // What a kept match would be: there, and handed back as it is, unlooked-at.
        drop(super::kept_anew(&super::match_name(query, 200, Mark::Unknown), |_: &Vec<String>| false, || vec!["gfKeptOne01".to_owned()]));
        assert_eq!(super::searched(query, 200, Mark::Unknown), ["gfKeptOne01"], "a kept match is not what this test takes it for");
        let _ = std::fs::remove_file(kept);
        let _ = std::fs::remove_file(super::kept_file(&format!("search EgIQAQ%3D%3D {}", query.to_lowercase())));
    });
}
