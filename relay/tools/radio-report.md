# House Radio curation report

Run on 2026-12-12 with relay/tools/curate-radio.mjs. Three runs shared one disk cache: 1800 + 237 + 4 = 2041 requests (Wikidata 6, YouTube 2035).
The first run stopped at its own hard cap (1800); no source ever answered with a bot check, a block, a 429 or a consent wall.

Verified means, on that day: YouTube oEmbed answered 200, the embed page reported previewPlayabilityStatus OK and playable in an embed, the length was 90-600 s and the video was not live. Titles and artists pass the relay chat filter (no slurs, no profanity) and the track validator (no media URL). At most 3 songs per credited artist; every credited artist kept at least 15 songs apart after the daily shuffle. Seeds are Wikidata songs whose genre matches the station (genre list in the tool).

## Current manifest (rebuilt after review)

The first build counted only the first credited artist of each song, so songs with several artists got round the limit of 3 per artist and the gap of 15 (for example 6 Rudimental songs in hype, 5 Jax Jones in club, 4 JVG in hiphop, Massive Attack 13 songs apart in study, and same-artist songs back to back in hype, hiphop and afterhours). The stations were rebuilt from the manifest's own verified tracks with every credited artist counted (the first three credits of each song, as written in the manifest). No new request was made and no track was added; stations that got shorter are reported as they are, not padded. Verification dates are unchanged.

| Station | Before | Dropped: 4th song of a credited artist | Dropped: artists too close | Verified now | Credited artists | Most songs by one artist | Cycle (h) | Min. hours before a repeat | Min. songs between one artist |
|---|---|---|---|---|---|---|---|---|---|
| study | 83 | 0 | 4 | 79 | 78 | 2 | 5.41 | 4.88 | 19 |
| afterhours | 160 | 0 | 5 | 155 | 177 | 2 | 9.82 | 9.32 | 20 |
| hiphop | 160 | 1 | 3 | 156 | 213 | 3 | 9.65 | 9.15 | 18 |
| club | 160 | 2 | 7 | 150 | 197 | 3 | 9.36 | 8.84 | 17 |
| indie | 160 | 0 | 1 | 159 | 165 | 2 | 10.61 | 10.09 | 26 |
| hype | 149 | 3 | 1 | 145 | 166 | 3 | 9.33 | 8.79 | 17 |
| **total** | 872 | | | 844 | | | | | |

After the second review one more club track was removed by hand: "Hunter", whose artist text read "Galantis Dilshadilu07celebrity's" (the Wikidata label had been edited into junk). The cache was gone, so the video could not be rechecked as the right song without new requests, and the track was dropped rather than corrected. Only that line was removed (club numbers above are after it); the other stations are unchanged. A scan of all 845 titles and artists for similar damage (digits inside words, possessive endings, 20+ character tokens, odd capitals, odd characters, repeated words, odd words) flagged 35 names; all the others are real or stylised names with nothing appended ("Ur So Gay", "C7osure", "6lack", "STAR6IXSE7EN", "Thefakesoundofprogress", "Plain White T's" and so on). The curator now drops such labels itself (damaged_label: letters, two or more digits and letters inside one word), and the House Radio test checks the shipped manifest for them.

## First build (superseded)

Candidates, checks and drop reasons of the original run; artist counts and gaps in this table counted first artists only.

| Station | Candidates | Checked | Verified | Artists | Cycle (h) | Min. hours before a repeat | Min. songs between one artist | Dropped (reason: count) |
|---|---|---|---|---|---|---|---|---|
| study | 167 | 140 | 83 | 71 | 5.69 | 5.12 | 19 | no_title_or_artist: 12, title_profanity: 1, duration_out_of_range: 12, oembed_404: 6, embed_unplayable: 13, artist_separation: 26 |
| afterhours | 562 | 187 | 160 | 160 | 10.16 | 9.65 | 153 | no_title_or_artist: 126, title_profanity: 4, oembed_404: 7, oembed_403: 5, oembed_401: 1, embed_unplayable: 13, duration_out_of_range: 1 |
| hiphop | 427 | 173 | 160 | 160 | 9.89 | 9.36 | 153 | no_title_or_artist: 111, title_profanity: 5, embed_unplayable: 9, oembed_404: 4 |
| club | 542 | 181 | 160 | 160 | 9.89 | 9.4 | 153 | no_title_or_artist: 97, embed_unplayable: 5, oembed_404: 13, oembed_403: 2, duration_out_of_range: 1 |
| indie | 826 | 192 | 160 | 160 | 10.67 | 10.15 | 153 | no_title_or_artist: 42, title_profanity: 1, oembed_403: 4, embed_unplayable: 14, oembed_404: 13, duration_out_of_range: 1 |
| hype | 382 | 181 | 149 | 149 | 9.59 | 9.02 | 142 | title_profanity: 1, no_title_or_artist: 35, duration_out_of_range: 6, embed_unplayable: 10, oembed_404: 4, oembed_403: 1, artist_separation: 11 |
| **total** | 2906 | 1054 | 872 | | | | | |

Notes:
- Candidates: unique YouTube ids from Wikidata after the title/artist filters; Checked: ids actually asked of YouTube (the rest were never needed or exceeded 3 per artist). "no_title_or_artist" are Wikidata rows without an English label.
- Minimum hours before a repeat and minimum songs between one artist are measured over a simulated week of the relay clock, daily shuffle included.
- study is short (79 tracks, 5.4 h after the rebuild) because Wikidata has few lo-fi/focus songs with a YouTube id; it is reported as is, not padded.
- Fit to the vibe comes from Wikidata genre tags and is loose in places (for example mainstream pop tagged pop rap or downtempo). The manifest stays approved: false until the owner has reviewed it.
- Since this review the curator stops a source at a 403 from YouTube (it may be a bot check) and counts an embed page without a clear playable-in-embed answer as not playable. The first build did neither: it counted 12 oEmbed 403s as dead videos and went on, and it treated a missing playable-in-embed answer as playable. Each kept track was still checked on its own (oEmbed 200, status OK, length, not live), but the first build's disk cache was deleted after the run, so whether every kept track had an explicit playable-in-embed answer cannot be rechecked without new requests. The next curator run applies both rules.
