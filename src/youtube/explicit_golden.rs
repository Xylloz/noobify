//! Thirty explicit songs, each with the uploads and records a search for it is answered
//! with, held to one question: does what plays have its words, at the record's length?
//!
//! The songs are real; the lists are made up in the shape YouTube answers in (nothing
//! was asked of it for them, and the ids are no video's). What each candidate sounds
//! like (`Heard`) is the list's own say, never seen by the matcher: YouTube marks a
//! cleaned-up record in no way but by leaving the explicit badge off, which it also
//! does for records that have nothing to clean.
//!
//! With `NOOBIFY_GOLDEN_OUT` naming a file (and `--features dev`), the scorecard is written
//! there.

use super::Mark::{self, Clean, Explicit, Unknown};
use super::tests_web::{matched_kept, video};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Heard {
    /// The song as it was made.
    Whole,
    /// Its words cut or silenced.
    Censored,
    /// Not the record: a film with scenes in it, another take, a fan's copy.
    Other,
}
use Heard::{Censored, Other, Whole};

/// Title, channel, length, whether the channel has YouTube's artist badge, how it sounds.
type Upload = (&'static str, &'static str, &'static str, bool, Heard);
/// Title, artists, length, whether it has the explicit badge, how it sounds.
type Record = (&'static str, &'static str, &'static str, bool, Heard);

struct Song {
    kind: &'static str,
    query: &'static str,
    secs: u32,
    mark: Mark,
    web: &'static [Upload],
    /// `None`: YouTube Music gave no answer.
    songs: Option<&'static [Record]>,
    /// "w0" is the first of `web`, "s0" the first of `songs`.
    want: &'static str,
}

const AUDIO: &str = "official audio over a silently cleaned release";
const STILL: &str = "official visualizer over a silently cleaned release";
const VIDEO: &str = "music video at the record's length over a cleaned release";
const LONG: &str = "music video too long: the release";
const FALLBACK: &str = "no official upload: the explicit release";
const TRAP: &str = "an upload that only looks official";
const CLEAN: &str = "a clean song stays clean";

#[rustfmt::skip]
fn songs() -> Vec<Song> {
    let song = |kind, query, secs, mark, web, songs, want| Song { kind, query, secs, mark, web, songs, want };
    vec![
        // The release has no badge and no explicit twin beside it: nothing says it is cleaned up.
        song(AUDIO, "Kendrick Lamar - m.A.A.d city", 350, Explicit, &[("Kendrick Lamar - m.A.A.d city (Official Audio)", "Kendrick Lamar", "5:51", true, Whole)], Some(&[("m.A.A.d city", "Kendrick Lamar", "5:50", false, Censored)]), "w0"),
        song(AUDIO, "Travis Scott, Drake - SICKO MODE", 312, Explicit, &[("Travis Scott - SICKO MODE (Official Audio) ft. Drake", "Travis Scott", "5:13", true, Whole), ("Travis Scott - SICKO MODE (Official Video) ft. Drake", "TravisScottVEVO", "5:23", true, Whole)], Some(&[("SICKO MODE", "Travis Scott", "5:12", false, Censored)]), "w0"),
        song(AUDIO, "Playboi Carti - Magnolia", 181, Unknown, &[("Playboi Carti - Magnolia (Official Video)", "Playboi Carti", "3:46", true, Other), ("Playboi Carti - Magnolia (Official Audio)", "Playboi Carti", "3:02", true, Whole)], Some(&[("Magnolia", "Playboi Carti", "3:01", false, Censored)]), "w1"),
        song(AUDIO, "21 Savage - a lot", 288, Explicit, &[("21 Savage - a lot (Official Audio)", "21 Savage", "4:49", true, Whole), ("a lot", "21 Savage", "4:48", true, Censored)], Some(&[("a lot", "21 Savage", "4:48", false, Censored)]), "w0"),
        song(AUDIO, "Pusha T - If You Know You Know", 202, Unknown, &[("Pusha T - If You Know You Know (Audio)", "PushaTVEVO", "3:23", true, Whole)], Some(&[("If You Know You Know", "Pusha T", "3:22", false, Censored)]), "w0"),
        song(AUDIO, "Future, Metro Boomin - Like That", 267, Explicit, &[("Future, Metro Boomin, Kendrick Lamar - Like That (Official Audio)", "Future", "4:28", true, Whole)], Some(&[("Like That", "Future & Metro Boomin", "4:27", false, Censored)]), "w0"),
        song(AUDIO, "Tyler, The Creator - Yonkers", 249, Explicit, &[("Tyler, The Creator - Yonkers (Audio)", "Tyler, The Creator", "4:10", true, Whole)], Some(&[("Yonkers", "Tyler, The Creator", "4:09", false, Censored)]), "w0"),
        song(AUDIO, "A$AP Rocky - Goldie", 192, Unknown, &[("A$AP Rocky - Goldie [Official Audio]", "ASAPROCKYVEVO", "3:13", true, Whole)], Some(&[("Goldie", "A$AP Rocky", "3:12", false, Censored)]), "w0"),
        // YouTube Music silent: its release is only an upload "of the artist's own".
        song(AUDIO, "JID - Surround Sound", 230, Explicit, &[("Surround Sound", "JID", "3:50", true, Censored), ("JID - Surround Sound (feat. 21 Savage & Baby Tate) [Official Audio]", "JID", "3:51", true, Whole)], None, "w1"),
        song(AUDIO, "Denzel Curry - Ultimate", 165, Unknown, &[("Ultimate", "Denzel Curry", "2:45", true, Censored), ("Denzel Curry - Ultimate (Official Audio)", "Denzel Curry", "2:46", true, Whole)], None, "w1"),
        // The release's badge is right: the official audio is still the one asked for.
        song(AUDIO, "Vince Staples - Norf Norf", 183, Explicit, &[("Vince Staples - Norf Norf (Official Audio)", "Vince Staples", "3:03", true, Whole)], Some(&[("Norf Norf", "Vince Staples", "3:03", true, Whole)]), "w0"),
        song(STILL, "Drake - First Person Shooter", 247, Explicit, &[("Drake - First Person Shooter ft. J. Cole (Official Visualizer)", "DrakeVEVO", "4:07", true, Whole)], Some(&[("First Person Shooter (feat. J. Cole)", "Drake", "4:07", false, Censored)]), "w0"),
        song(STILL, "Don Toliver - No Idea", 154, Unknown, &[("Don Toliver - No Idea [Official Visualizer]", "Don Toliver", "2:35", true, Whole)], Some(&[("No Idea", "Don Toliver", "2:34", false, Censored)]), "w0"),
        song(STILL, "Lil Uzi Vert - Just Wanna Rock", 124, Explicit, &[("Lil Uzi Vert - Just Wanna Rock Official Visualizer", "LIL UZI VERT", "2:05", true, Whole)], Some(&[("Just Wanna Rock", "Lil Uzi Vert", "2:03", false, Censored)]), "w0"),
        song(STILL, "Baby Keem, Kendrick Lamar - family ties", 252, Explicit, &[("Baby Keem, Kendrick Lamar - family ties (Official Lyric Video)", "Baby Keem", "4:13", true, Whole), ("Baby Keem, Kendrick Lamar - family ties (Official Video)", "Baby Keem", "4:13", true, Whole)], Some(&[("family ties", "Baby Keem & Kendrick Lamar", "4:12", false, Censored)]), "w0"),
        song(VIDEO, "Chief Keef - Love Sosa", 246, Explicit, &[("Chief Keef - Love Sosa (Official Video)", "ChiefKeefVEVO", "4:07", true, Whole)], Some(&[("Love Sosa", "Chief Keef", "4:06", false, Censored)]), "w0"),
        song(VIDEO, "Danny Brown - Ain't It Funny", 177, Unknown, &[("Danny Brown - Ain't it Funny (Official Video)", "Danny Brown", "2:58", true, Whole)], Some(&[("Ain't It Funny", "Danny Brown", "2:57", false, Censored)]), "w0"),
        song(VIDEO, "Freddie Gibbs, Madlib - Crime Pays", 183, Explicit, &[("Freddie Gibbs & Madlib - Crime Pays (Official Video)", "Freddie Gibbs", "3:05", true, Whole)], Some(&[("Crime Pays", "Freddie Gibbs & Madlib", "3:04", false, Censored)]), "w0"),
        // Known to be explicit with only an unbadged release: a few seconds of intro are the lesser harm.
        song(VIDEO, "Pop Smoke - Dior", 216, Explicit, &[("POP SMOKE - DIOR (OFFICIAL VIDEO)", "POP SMOKE", "3:43", true, Whole)], Some(&[("Dior", "Pop Smoke", "3:36", false, Censored)]), "w0"),
        // Films, skits and long intros.
        song(LONG, "Kendrick Lamar - Alright", 219, Explicit, &[("Kendrick Lamar - Alright (Official Music Video)", "KendrickLamarVEVO", "6:55", true, Other)], Some(&[("Alright", "Kendrick Lamar", "3:39", false, Censored), ("Alright", "Kendrick Lamar", "3:39", true, Whole)]), "s1"),
        song(LONG, "J. Cole - Wet Dreamz", 239, Unknown, &[("J. Cole - Wet Dreamz (Official Music Video)", "JColeVEVO", "4:24", true, Other)], Some(&[("Wet Dreamz", "J. Cole", "3:59", true, Whole)]), "s0"),
        song(LONG, "Tyler, The Creator - WUSYANAME", 121, Explicit, &[("Tyler, The Creator - WUSYANAME (Official Video)", "Tyler, The Creator", "2:36", true, Other)], Some(&[("WUSYANAME", "Tyler, The Creator", "2:01", true, Whole)]), "s0"),
        song(LONG, "Kanye West - Runaway", 548, Explicit, &[("Kanye West - Runaway (Full-length Film)", "KanyeWestVEVO", "34:33", true, Other), ("Kanye West - Runaway (Video Version) ft. Pusha T", "KanyeWestVEVO", "7:56", true, Other)], Some(&[("Runaway", "Kanye West", "9:08", true, Whole)]), "s0"),
        song(LONG, "Kendrick Lamar - HUMBLE.", 177, Explicit, &[("Kendrick Lamar - HUMBLE.", "Kendrick Lamar", "3:04", true, Other)], Some(&[("HUMBLE.", "Kendrick Lamar", "2:57", false, Censored), ("HUMBLE.", "Kendrick Lamar", "2:57", true, Whole)]), "s1"),
        song(FALLBACK, "Mobb Deep - Shook Ones, Pt. II", 325, Unknown, &[("Mobb Deep - Shook Ones Part II (Lyrics)", "90s Rap Vault", "5:26", false, Other)], Some(&[("Shook Ones, Pt. II", "Mobb Deep", "5:25", false, Censored), ("Shook Ones, Pt. II", "Mobb Deep", "5:25", true, Whole)]), "s1"),
        // The cleaned-up release is cut shorter than the one it was made from.
        song(FALLBACK, "Three 6 Mafia - Stay Fly", 236, Explicit, &[], Some(&[("Stay Fly", "Three 6 Mafia", "3:48", false, Censored), ("Stay Fly", "Three 6 Mafia", "3:56", true, Whole)]), "s1"),
        // Not the artist's channel, whatever the title says; and the artist's own cleaned-up cut.
        song(TRAP, "Drake - Nonstop", 238, Explicit, &[("Drake - Nonstop (Official Audio)", "Rap Vault", "3:58", false, Other)], Some(&[("Nonstop", "Drake", "3:58", true, Whole)]), "s0"),
        song(TRAP, "Cardi B - WAP", 187, Explicit, &[("Cardi B - WAP feat. Megan Thee Stallion [Official Audio] (Clean)", "Cardi B", "3:07", true, Censored)], Some(&[("WAP (feat. Megan Thee Stallion)", "Cardi B", "3:07", true, Whole)]), "s0"),
        song(TRAP, "Jack Harlow - WHATS POPPIN", 139, Explicit, &[("Jack Harlow - WHATS POPPIN (Bleeped) [Official Audio]", "Jack Harlow", "2:19", true, Censored), ("Jack Harlow - WHATS POPPIN (Official Audio)", "Jack Harlow", "2:20", false, Other), ("Jack Harlow - WHATS POPPIN (Official Lyric Video)", "Jack Harlow", "2:20", true, Whole)], Some(&[("WHATS POPPIN", "Jack Harlow", "2:19", false, Censored)]), "w2"),
        song(CLEAN, "Mac Miller - Donald Trump", 165, Clean, &[("Mac Miller - Donald Trump (Official Audio)", "Mac Miller", "2:46", true, Whole)], Some(&[("Donald Trump", "Mac Miller", "2:45", false, Censored), ("Donald Trump", "Mac Miller", "2:45", true, Whole)]), "s0"),
    ]
}

fn upload(id: &str, (title, by, length, badge, _): &Upload, at: usize) -> Value {
    let mut row = video(id, title, by, length, &format!("{} views", 90_000_000 / (at + 1)));
    if *badge {
        row["videoRenderer"]["ownerBadges"] = json!([{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_VERIFIED_ARTIST" } }]);
    }
    row
}

fn record(id: &str, (title, by, length, badge, _): &Record) -> Value {
    let column = |text: &str| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": text }] } } });
    let mut row = json!({ "playlistItemData": { "videoId": id }, "flexColumns": [column(title), column(&format!("{by} • Album • {length}")), column("900M plays")] });
    if *badge {
        row["badges"] = json!([{ "musicInlineBadgeRenderer": { "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" } } }]);
    }
    json!({ "musicResponsiveListItemRenderer": row })
}

fn secs_of(length: &str) -> u32 {
    length.split(':').fold(0, |all, part| all * 60 + part.parse::<u32>().unwrap())
}

#[test]
fn explicit_songs_play_with_their_words_at_the_records_length() {
    let all = songs();
    assert_eq!(all.len(), 30);
    let (mut right, mut worded, mut level, mut off) = (0, 0, 0, 0);
    let (mut wrong, mut card) = (Vec::new(), String::from("song\tkind\tmark\twanted\tplayed\theard\toff_s\tright\n"));
    for (n, s) in all.iter().enumerate() {
        let id = |from: char, at: usize| format!("eg{from}{n:03}x{at:04}");
        let web = s.web.iter().enumerate().map(|(at, u)| upload(&id('w', at), u, at));
        // (Always an answer, of nothing like the song: an empty one is asked for again.)
        let web = web.chain([video("egNothing01", "Weather at noon", "Uploader", "0:31", "12 views")]).collect();
        let records = s.songs.map(|r| r.iter().enumerate().map(|(at, r)| record(&id('s', at), r)).collect());
        let (ids, _) = matched_kept(s.query, s.secs, web, records, s.mark);
        let took = ids.first().cloned().unwrap_or_default();
        let found = s.web.iter().enumerate().map(|(at, u)| (id('w', at), format!("w{at}"), u.0, u.1, u.2, u.4));
        let mut found = found.chain(s.songs.iter().flat_map(|r| r.iter()).enumerate().map(|(at, r)| (id('s', at), format!("s{at}"), r.0, r.1, r.2, r.4)));
        let Some((_, at, title, by, length, heard)) = found.find(|f| f.0 == took) else {
            wrong.push(format!("{}: nothing of its own ({ids:?})", s.query));
            continue;
        };
        let apart = secs_of(length).abs_diff(s.secs);
        let ok = at == s.want;
        right += usize::from(ok);
        worded += usize::from(heard == Whole || s.mark == Clean && heard == Censored);
        level += usize::from(apart <= 3);
        off += apart;
        card += &format!("{}\t{}\t{:?}\t{}\t{at} {title} / {by}\t{heard:?}\t{apart}\t{ok}\n", s.query, s.kind, s.mark, s.want);
        if !ok {
            wrong.push(format!("{}: {at} ({title} / {by}, {heard:?}), not {}", s.query, s.want));
        }
    }
    card += &format!("TOTAL\t{} songs\tright {right}\tas wanted to be heard {worded}\twithin 3 s {level}\tmean off {:.2} s\n", all.len(), f64::from(off) / all.len() as f64);
    if let Some(out) = crate::args::var_os("NOOBIFY_GOLDEN_OUT") {
        std::fs::write(out, card).unwrap();
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
