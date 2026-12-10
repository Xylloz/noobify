//! YouTube Music's "Songs" (music.youtube.com), read for matching a song to its audio:
//! the records the labels delivered, each marked explicit or not. Only there is it
//! known which of two alike records is the one as it was made and which the
//! cleaned-up one; YouTube's own search has no such mark.
//!
//! Nothing is asked here: the rows are those `note_record_kinds` already asked for.
//! Kept apart so that retiring music.youtube.com is deleting this file, its `mod`
//! line and its one call in `searched`; matching goes on from YouTube's uploads alone.

use super::Mark;
use serde_json::Value;

/// A record as YouTube Music lists it: the label's own audio of a song.
pub(super) struct Release {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) artists: String,
    pub(super) secs: f64,
    pub(super) plays: f64,
    /// Marked explicit. A record with swearing on it is usually there twice, as it
    /// was made and cleaned up, under the same title; only this tells them apart.
    pub(super) explicit: bool,
}

/// The records among YouTube Music's "Songs" rows.
pub(super) fn releases(rows: &[Value]) -> Vec<Release> {
    rows.iter()
        .filter_map(|v| {
            let id = v["playlistItemData"]["videoId"].as_str().filter(|id| id.len() == 11)?.to_owned();
            // "Artist & Other • Album • 2:57"
            let about = super::column(v, 1);
            let parts: Vec<&str> = about.split('•').map(str::trim).collect();
            let secs = super::clock_secs(parts.last()?)?;
            let explicit = v["badges"].as_array().is_some_and(|b| b.iter().any(|b| b["musicInlineBadgeRenderer"]["icon"]["iconType"] == "MUSIC_EXPLICIT_BADGE"));
            Some(Release { id, title: super::column(v, 0), artists: parts.first()?.to_string(), secs, plays: super::count(&super::column(v, 2)).unwrap_or(0) as f64, explicit })
        })
        .collect()
}

/// How well each of YouTube Music's records fits the song, as `fit_of` measures a
/// video: a label's audio is held as an "Artist - Topic" upload (the label's own only
/// when named for one of the song's artists, so a cover act's record gains nothing);
/// and of a record that is there both ways, the one as it was made is put first and
/// the cleaned-up one behind every other good upload. Only a record by the same
/// artists is its twin: a cover act's explicit record named as the song ("One Dance"
/// by Vchenay) says nothing of the song's own. A song known to be explicit (`mark`, from
/// its catalogue) holds its explicit record higher still; one known to be clean is the
/// cleaned-up one, which then comes before its explicit twin (more played, usually).
pub(super) fn release_fits(artist: &str, title: &str, secs: u32, mark: Mark, found: &[Release]) -> Vec<(f32, String)> {
    let norm = crate::lyrics::norm;
    found
        .iter()
        .filter_map(|r| {
            let fit = super::fit_of(artist, title, secs, &r.title, &format!("{} - Topic", r.artists), r.secs, r.plays)?;
            let twin = found.iter().any(|o| o.explicit != r.explicit && norm(&o.title) == norm(&r.title) && norm(&o.artists) == norm(&r.artists) && (o.secs - r.secs).abs() <= 3.0);
            let marked = match (mark, r.explicit) {
                (Mark::Explicit, true) => 0.30,
                (Mark::Unknown, true) => 0.15,
                (Mark::Clean, true) if twin => -0.15,
                (Mark::Explicit | Mark::Unknown, false) if twin => -0.5,
                _ => 0.0,
            };
            Some((fit + marked, r.id.clone()))
        })
        .collect()
}

/// Puts YouTube Music's records (`rows`) among the uploads YouTube's search found
/// (`scored`): a record that is also among the uploads keeps its mark as a record,
/// since only there is it known which of two alike is the cleaned-up one.
pub(super) fn rescore(artist: &str, title: &str, secs: u32, mark: Mark, rows: &[Value], scored: &mut Vec<(f32, String)>) {
    let records = release_fits(artist, title, secs, mark, &releases(rows));
    scored.retain(|(_, id)| !records.iter().any(|r| r.1 == *id));
    scored.extend(records);
}

#[cfg(test)]
mod tests {
    use crate::youtube::Mark;
    use crate::youtube::tests_web::{matched, matched_asking, video};
    use serde_json::{Value, json};

    fn column(text: &str) -> Value {
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": text }] } } })
    }

    /// A row of YouTube Music's "Songs" as it answers (as its answer for "HUMBLE." had
    /// them): title; "artists • album • length"; plays; the explicit badge when marked.
    fn record(id: &str, title: &str, artists: &str, length: &str, plays: &str, explicit: bool) -> Value {
        let mut row = json!({ "playlistItemData": { "videoId": id }, "flexColumns": [column(title), column(&format!("{artists} • Album • {length}")), column(&format!("{plays} plays"))] });
        if explicit {
            row["badges"] = json!([{ "musicInlineBadgeRenderer": { "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" }, "accessibilityData": { "accessibilityData": { "label": "Explicit" } } } }]);
        }
        json!({ "musicResponsiveListItemRenderer": row })
    }

    fn release(id: &str, title: &str, artists: &str, secs: f64, explicit: bool) -> super::Release {
        super::Release { id: id.into(), title: title.into(), artists: artists.into(), secs, plays: 1.6e9, explicit }
    }

    /// The badge and the rest of a row are read as YouTube Music sends them.
    #[test]
    fn a_songs_row_is_read_with_its_explicit_badge() {
        // (As `note_record_kinds` gives them: each row's renderer.)
        let rows = [record("H4RELGc9su8", "HUMBLE.", "Kendrick Lamar", "2:57", "1.6B", true), record("9fLtsX4K1TY", "HUMBLE. (Clean)", "Someone Else", "2:57", "20K", false)];
        let found = super::releases(&rows.map(|r| r["musicResponsiveListItemRenderer"].clone()));
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].id.as_str(), found[0].title.as_str(), found[0].artists.as_str(), found[0].secs, found[0].explicit), ("H4RELGc9su8", "HUMBLE.", "Kendrick Lamar", 177.0, true));
        assert!((found[0].plays - 1.6e9).abs() < 1.0);
        assert!(!found[1].explicit);
    }

    /// Of a record there both ways, the one as it was made comes before the cleaned-up
    /// one by far; alone, a record without the mark is simply the record.
    #[test]
    fn the_explicit_record_beats_its_unbadged_twin() {
        let fits = super::release_fits("Kendrick Lamar", "HUMBLE.", 177, Mark::Unknown, &[release("clean", "HUMBLE.", "Kendrick Lamar", 177.0, false), release("made", "HUMBLE.", "Kendrick Lamar", 178.0, true)]);
        let of = |id: &str| fits.iter().find(|f| f.1 == id).unwrap().0;
        assert!(of("made") > of("clean") + 0.5, "{fits:?}");
        let alone = super::release_fits("Kendrick Lamar", "HUMBLE.", 177, Mark::Unknown, &[release("only", "HUMBLE.", "Kendrick Lamar", 177.0, false)]);
        assert!(alone[0].0 > 1.0, "{alone:?}");
        // More than 3 seconds apart, it is another cut, not a twin.
        let apart = super::release_fits("Kendrick Lamar", "HUMBLE.", 177, Mark::Unknown, &[release("other", "HUMBLE.", "Kendrick Lamar", 171.0, false), release("made", "HUMBLE.", "Kendrick Lamar", 177.0, true)]);
        assert!(apart.iter().find(|f| f.1 == "other").unwrap().0 > 0.8, "{apart:?}");
        // A song its catalogue says is explicit holds the explicit record higher still.
        let wanted = super::release_fits("Kendrick Lamar", "HUMBLE.", 177, Mark::Explicit, &[release("made", "HUMBLE.", "Kendrick Lamar", 178.0, true)]);
        assert!((wanted[0].0 - of("made") - 0.15).abs() < 0.001, "{wanted:?}");
    }

    /// A song Spotify says is clean plays its clean record, not the explicit twin, however
    /// much more that is played; with no clean one there, the explicit one isn't marked
    /// down. Not known, or explicit, the explicit one is put first as ever.
    #[test]
    fn a_song_known_to_be_clean_plays_its_clean_record() {
        let both = || [super::Release { plays: 20_000.0, ..release("clean", "HUMBLE.", "Kendrick Lamar", 177.0, false) }, release("made", "HUMBLE.", "Kendrick Lamar", 177.0, true)];
        let fit = |mark, id: &str| super::release_fits("Kendrick Lamar", "HUMBLE.", 177, mark, &both()).into_iter().find(|f| f.1 == id).unwrap().0;
        assert!(fit(Mark::Clean, "clean") > fit(Mark::Clean, "made"));
        assert!((fit(Mark::Clean, "clean") - fit(Mark::Unknown, "clean") - 0.5).abs() < 0.001, "the clean record is still marked down");
        for mark in [Mark::Unknown, Mark::Explicit] {
            assert!(fit(mark, "made") > fit(mark, "clean") + 0.5, "{mark:?}");
        }
        let alone = |mark| super::release_fits("Kendrick Lamar", "HUMBLE.", 177, mark, &[release("made", "HUMBLE.", "Kendrick Lamar", 177.0, true)])[0].0;
        assert!((alone(Mark::Unknown) - alone(Mark::Clean) - 0.15).abs() < 0.001);
        // As matched whole, the two songs searched for by the same words.
        let songs = vec![record("H4RELGc9su8", "HUMBLE.", "Kendrick Lamar", "2:57", "1.6B", true), record("9fLtsX4K1TY", "HUMBLE.", "Kendrick Lamar", "2:57", "20K", false)];
        let web = vec![video("tvTRZJ-4EyI", "Kendrick Lamar - HUMBLE.", "Kendrick Lamar", "3:04", "1,100,000,000 views")];
        for (mark, first) in [(Mark::Clean, "9fLtsX4K1TY"), (Mark::Unknown, "H4RELGc9su8"), (Mark::Explicit, "H4RELGc9su8")] {
            let ids = matched("Kendrick Lamar - HUMBLE.", 177, web.clone(), Some(songs.clone()), mark);
            assert_eq!(ids.first().map(String::as_str), Some(first), "{mark:?}: {ids:?}");
        }
    }

    /// A record is held as the label's own "- Topic" upload: 0.25 over the same audio
    /// on a channel that credits the artist but isn't theirs.
    #[test]
    fn a_record_has_the_labels_topic_bonus() {
        let record = super::release_fits("Kendrick Lamar", "HUMBLE.", 177, Mark::Unknown, &[release("r", "HUMBLE. live at Glastonbury", "Kendrick Lamar", 177.0, false)])[0].0;
        let upload = super::super::fit_of("Kendrick Lamar", "HUMBLE.", 177, "HUMBLE. live at Glastonbury", "Kendrick Lamar Fans", 177.0, 1.6e9).unwrap();
        let topic = super::super::fit_of("Kendrick Lamar", "HUMBLE.", 177, "HUMBLE. live at Glastonbury", "Kendrick Lamar - Topic", 177.0, 1.6e9).unwrap();
        assert!((record - topic).abs() < 0.001, "{record} against {topic}");
        assert!((record - upload - 0.25).abs() < 0.001, "{record} against {upload}");
    }

    /// "HUMBLE.": YouTube's search has an unbadged art track the length of the record
    /// on the artist's channel, and not the explicit one; YouTube Music's "Songs" has
    /// the explicit one. The explicit one is the match, and no player is asked.
    #[test]
    fn humble_plays_as_it_was_made() {
        let web = vec![
            video("ov4WobPqoSA", "HUMBLE.", "Kendrick Lamar", "2:57", "10,700,000 views"),
            video("tvTRZJ-4EyI", "Kendrick Lamar - HUMBLE.", "Kendrick Lamar", "3:04", "1,100,000,000 views"),
        ];
        let songs = vec![record("H4RELGc9su8", "HUMBLE.", "Kendrick Lamar", "2:57", "1.6B", true), record("9fLtsX4K1TY", "HUMBLE. (Clean)", "Someone Else", "2:57", "20K", false)];
        for mark in [Mark::Unknown, Mark::Explicit] {
            // (What it asked is read with the match: after, another test may have begun.)
            let (ids, kept, asked) = matched_asking("Kendrick Lamar - HUMBLE.", 177, web.clone(), Some(songs.clone()), mark);
            assert!(kept, "{mark:?}: not kept");
            assert_eq!(ids.first().map(String::as_str), Some("H4RELGc9su8"), "{mark:?}: {ids:?}");
            assert!(asked.iter().all(|url| !url.contains("/player")), "{asked:?}");
            assert_eq!(asked.iter().filter(|url| url.contains("music.youtube.com")).count(), 1, "{asked:?}");
        }
    }

    /// The guard of "One Dance" (Drake, Wizkid, Kyla): YouTube Music's "Songs" lists
    /// cover acts' records named as the song (a karaoke act's piano take, "One Dance" by
    /// Vchenay, by 8-Bit Misfits). Held as records they would have the label's 0.25
    /// and come first; a record counts as the label's only when its artist is the
    /// song's, so the song itself comes before every one of them. Nor does a cover
    /// act's explicit record named alike mark the song's own record down as its twin.
    #[test]
    fn one_dance_covers_on_youtube_music_stay_behind_the_song() {
        let web = vec![
            video("ki0Ocze98U8", "Drake - One Dance (Lyrics) ft. Wizkid & Kyla", "Billion Stars", "2:55", "447,800,000 views"),
            video("FOqKN-ouAUE", "One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Drake Media", "2:55", "48,500,000 views"),
            video("mym4sKoAnKs", "One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Dymnd", "2:57", "50,700,000 views"),
        ];
        let songs = vec![
            record("Uva3ynLVKXg", "One Dance (Piano Version) [Originally performed by Drake feat. Kyla & Wizkid] (feat. Kyla & Wizkid)", "Karaoke Studio Sessions", "2:54", "125", false),
            record("KrgalYMImJE", "One Dance", "Vchenay", "2:51", "14K", true),
            record("Tb5R8HcCK-M", "One Dance", "8-Bit Misfits", "2:54", "10K", false),
            record("dRiKSVdGaQ0", "One Dance", "Drake", "2:54", "2.1B", false),
        ];
        let ids = matched("Drake, Wizkid, Kyla - One Dance", 174, web, Some(songs), Mark::Unknown);
        let real = ["dRiKSVdGaQ0", "mym4sKoAnKs", "FOqKN-ouAUE", "ki0Ocze98U8"];
        assert_eq!(ids.first().map(String::as_str), Some("dRiKSVdGaQ0"), "{ids:?}");
        let last_real = ids.iter().rposition(|id| real.contains(&id.as_str())).unwrap();
        for cover in ["Uva3ynLVKXg", "KrgalYMImJE", "Tb5R8HcCK-M"] {
            assert!(ids.iter().position(|id| id == cover).is_none_or(|at| at > last_real), "{cover}: {ids:?}");
        }
    }
}
