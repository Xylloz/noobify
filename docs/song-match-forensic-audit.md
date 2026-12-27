# Why an obvious official release loses the automatic choice

A report, not a change: the song matcher is exactly as it was. It answers one question. In
the "Wrong version" window the official release often stands first. Why did noobify play
something else by itself?

> **Since "m5" (December 2026) the order is another one**: the artist's own upload (official
> audio, a visualizer, their video at the record's length) comes before the catalogue's
> record. The tables below are as they were measured before that. See `src/youtube/official.rs`
> and the last section.

## The short answer

**The window and the automatic choice are two different lists, made from two different
searches.** Standing first in the window is no judgement on the upload: nothing there is
scored.

Two things then make the official release lose, most often together:

1. **Words after a dash in the catalogue's title.** Spotify writes
   "Bohemian Rhapsody - Remastered 2011". The matcher looks for *all* those words in an
   upload's title. The official one is called "Bohemian Rhapsody", so it has too few of
   them and is left out before anything is scored. A fan's copy that repeats "Remastered"
   stays in, and wins.
2. **A bare title is worth more than being official.** An upload called just "Glass", from
   anybody who names the artist, earns 0.30. The label's own record earns 0.25, and "Nova
   Kade - Glass (Official Audio)" on Nova Kade's own channel earns 0.10.

The choice is then kept for a month, so a wrong one keeps playing.

## The two ways, side by side

| | "Wrong version" window | Automatic choice |
|---|---|---|
| Words searched for | First artist and the tidied title: `Queen Bohemian Rhapsody` (`versions::release_of`) | Up to three artists and the title as the catalogue has it: `Queen - Bohemian Rhapsody - Remastered 2011` (`youtube::source_for`) |
| Where it looks | Spotify's and the open catalogues' records, then YouTube, then SoundCloud | YouTube Music's "Songs" and YouTube's search. Catalogue records are never candidates |
| Left out | Almost nothing | Less than 60 % of the title's words found; more than 30 s off in length |
| Order | Up to five catalogue records lead, then YouTube's uploads in YouTube's own order | By score: words, artist, length, label's record, artist's channel, explicit mark, warning words (live, cover, remix, …) |
| Ties | – | Plays (at most 0.10), then the order they came in |
| Kept | Only what the listener picks, for good | A month (720 hours). Only a blind guess is not kept |
| When | Each time the window opens | Once: when the song is first played, or got ready before that |

Two consequences are easy to miss:

- The entry at the very top is often a **catalogue record, not an upload**. The matcher
  never had it to choose from. Picking it swaps the song for that record, and then the same
  matcher looks for *its* upload. It usually gets that right only because the new record has
  a tidier title.
- A song added directly as a YouTube upload is not matched at all.

## The causes, with proof

Every proof below is a test in `src/youtube/match_audit.rs`. "Real" means YouTube's own
answer, recorded on 2026-12-20. "Made up" means a list written for this report, artists
included.

### 1. Words after a dash count as wanted words (real)

`Queen - Bohemian Rhapsody - Remastered 2011`, 354 s:

| Candidate | What happens |
|---|---|
| "Queen – Bohemian Rhapsody (Official Video Remastered)", the band's channel | left out: no score at all |
| "Bohemian Rhapsody", the label's record | left out: no score at all |
| A fan's "… Official Video Remastered 4k … Boosted Volume" | **chosen** |

With the same list and the title "Bohemian Rhapsody", the fan's copy is gone and an upload on
Queen's own channel is chosen. (Not the label's record: that is cause 2.)

`David Bowie - "Heroes" - 2017 Remaster`, 371 s: no candidate has enough of the words, so
the matcher guesses blindly and plays YouTube's first answer, the 3:36 single. The 6:12
album version is in the list. With the tidied title it is chosen.

Not every such song goes wrong. "Here Comes The Sun - Remastered 2009" comes out right,
because its own title is long enough for its words to make up 60 %. Short titles suffer
most. The same words **in brackets** leave nothing out, because brackets are thrown away
before comparing. This is why it looks random: Spotify writes a dash, Deezer writes
brackets. Brackets have a fault of their own, see cause 4.

### 2. A bare title beats being official (real, but mild there; made up, plain there)

+0.30 is given for a title equal to the song's with the artist credited and the length
within 3 s, whoever uploaded it. A label's record gets +0.25 instead, and the artist's own
channel or "Official Audio" +0.10. So being recognised as the label's record *costs* 0.05
against a same-titled upload.

| Real list | Chosen | Left behind |
|---|---|---|
| `Michael Jackson - Billie Jean` | an upload with 6.2 million plays | the label's record, 3.5 billion plays |
| `Queen - Bohemian Rhapsody` | an upload on Queen's channel with 40,728 plays | the label's record, 2.7 billion plays |

Both uploads chosen are probably the same recording. Nobody listened to them for this
report, so treat these two as mild. The made-up lists show where it hurts: "Glass (Nova
Kade)" on a fan's channel, or a cover that does not say it is one, beats the artist's
official audio and even the label's record.

### 3. " x ", " with " and " feat" cut an upload's title short (made up)

Everything after these words is dropped, meant for "Song feat. Someone". But in
"Juno X - Glass", "Sleep With Owls - Glass" or "Nova Kade x Mia Rowe - Glass" the song's
name comes *after* them, so it is gone and the official upload is left out. In the same way
"Stay With Me" is compared as "Stay".

### 4. Text in brackets is never compared (one real case, the rest made up)

That helps in cause 1 and hurts here. If the song wanted is "Glass (Kilo Remix)",
"Glass (Live)" or "Glass (Nova's Version)", nothing says which record has it. Both look
like "Glass", the remix even loses points for the word "remix", and the more played one
wins. A real case: `Journey - Don't Stop Believin' (2022 Remaster)` plays the original
master, not the 2022 one. With the same words after a dash it comes out right.

Because "Glass (Kilo Remix)" looks like "Glass", an explicit remix also passes for the
explicit twin of the plain record, which then loses 0.50 for being the tame one. "Glass House" and "Glass Pt. 2" also count as a full match for "Glass".

### 5. The choice is made once, and kept for a month (made up list, real code path)

If YouTube Music does not answer in that one moment, the choice is made from YouTube's
search alone, and a fan's copy chosen that way is kept for the month like any other. The
window searches afresh each time, so later it shows the official release on top.

Two more moments can change what plays: if the best upload fails to download, the next best
takes its place; and while YouTube limits noobify, SoundCloud's copy stands in.

### 6. Smaller ones (made up)

- Warning words are English only: "En Vivo" or "кавер" cost nothing. "In the style of" and
  "backing track" are not known either.
- A title in another script than the catalogue's is left out.
- A short artist name is found inside a longer one ("Ren" in "Karen").
- For a song known to be explicit, the explicit mark (+0.30) outweighs "remix" (−0.25).
- If the song is not there at all, another artist's song of the same title and length is
  taken.
- A catalogue length more than 30 s off leaves the official release out.

An official **video** losing to the album recording is intended when the video is cut
longer. It is not counted as wrong here.

## Song by song: real lists

Title / channel or artist / length. "(record)" is an entry of YouTube Music's "Songs".
5 of 12 are wrong today.

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Queen - Bohemian Rhapsody - Remastered 2011 | Queen – Bohemian Rhapsody Official Video Remastered 4k 2160p / Uploader 4 / 6:00 | Bohemian Rhapsody / Queen / 5:55 (record) | **wrong** | two words of four in the official titles: left out |
| Queen - Bohemian Rhapsody | Bohemian Rhapsody / Queen Official / 5:55 | Bohemian Rhapsody / Queen / 5:55 (record) | **wrong** | the bare upload title earns 0.30, the label's record 0.25 |
| Lil Nas X, Billy Ray Cyrus - Old Town Road - Remix | Old Town Road (Remix) (feat. Billy Ray Cyrus) / Lil Nas X / 2:38 (record) | the same | right |  |
| Lil Nas X - Old Town Road (Remix) | Old Town Road (Remix) (feat. Billy Ray Cyrus) / Lil Nas X / 2:38 (record) | the same | right |  |
| The Beatles - Here Comes The Sun - Remastered 2009 | Here Comes The Sun (Remastered 2009) / The Beatles / 3:06 (record) | the same | right | long enough a title to survive its extra words |
| The Beatles - Here Comes The Sun | Here Comes The Sun (Remastered 2009) / The Beatles / 3:06 (record) | the same | right |  |
| David Bowie - "Heroes" - 2017 Remaster | Heroes / David Bowie / 3:36 (record) | "Heroes" / David Bowie / 6:12 (record) | **wrong** | nothing has enough of the words: a blind guess at YouTube's first |
| David Bowie - "Heroes" | "Heroes" / David Bowie / 6:12 (record) | the same | right |  |
| YOASOBI - アイドル | アイドル / YOASOBI / 3:34 (record) | the same | right |  |
| Michael Jackson - Billie Jean | Billie Jean / Michael Jackson / 4:55 | Billie Jean / Michael Jackson / 4:55 (record) | **wrong** | the bare upload title earns 0.30, the label's record 0.25 |
| Journey - Don't Stop Believin' (2022 Remaster) | Don't Stop Believin' / journey / 4:11 | Don't Stop Believin' (2022 Remaster) / Journey / 4:10 (record) | **wrong** | brackets are thrown away, so the remaster asked for counts for nothing; plays decide |
| Journey - Don't Stop Believin' - 2022 Remaster | Don't Stop Believin' (2022 Remaster) / Journey / 4:10 (record) | the same | right |  |

## Song by song: made-up lists

32 of 67 are wrong today. The songs are 3:20 long unless the reason says otherwise.

### Official or cover

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | the record has the record's length |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | only the song's own artist counts as the label |
| Nova Kade - Glass | Glass (Nova Kade) / Vinyl Nights / 3:20 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | a bare title earns 0.30, the artist's own channel 0.10 |
| Nova Kade - Glass | Glass / Nova Kade Fans / 3:20 | Nova Kade - Glass / Nova Kade / 3:20 | **wrong** | a bare title earns 0.30, the artist's own channel 0.10 |
| Nova Kade - Glass | Glass (Nova Kade) / Mia Rowe / 3:21 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | a cover that does not say so, under a bare title |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | the word cover costs 0.25 |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | official audio earns 0.10 |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | piano and tribute cost |
| Nova Kade - Glass | Glass (Nova Kade) / Vinyl Nights / 3:20 | Glass / Nova Kade / 3:20 (record) | **wrong** | a bare title earns 0.30, the label's own record 0.25 |

### Live

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | the word live costs 0.15 |
| Nova Kade - Glass | Glass (Live) / Nova Kade / 3:21 (record) | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | a live record gains 0.25 as the label's and loses 0.15: level with the official audio, then plays decide |
| Nova Kade - Glass | Nova Kade - Glass (En Vivo) / Nova Kade / 3:21 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | live is only known in English; then plays decide |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | more than 30 s off is left out |
| Nova Kade - Glass - Live at Red Hall | Nova Kade - Glass (Official Video) / Nova Kade / 3:24 | Glass (Live at Red Hall) / Nova Kade / 3:20 (record) | **wrong** | the words after the dash are looked for, those in brackets are thrown away: the right record is left out |
| Nova Kade - Glass (Live) | Glass / Nova Kade / 3:20 (record) | Glass (Live) / Nova Kade / 3:20 (record) | **wrong** | a live song asked for does not count for a live record, nor against another |

### Remix

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | the word remix costs 0.25 |
| Nova Kade - Glass - Kilo Remix | Nova Kade - Glass (Official Video) / Nova Kade / 3:24 | Glass (Kilo Remix) / Nova Kade / 3:20 (record) | **wrong** | the words after the dash are looked for, those in brackets are thrown away |
| Nova Kade - Glass (Kilo Remix) | Glass / Nova Kade / 3:22 (record) | Glass (Kilo Remix) / Nova Kade / 3:20 (record) | **wrong** | a remix asked for does not count for the remix; then plays decide |
| Nova Kade - Glass (Kilo Remix) | Glass (Kilo Remix) / Nova Kade / 4:10 (record) | the same | right | the length tells them apart |
| Nova Kade - Glass | Glass (Kilo Remix) [E] / Nova Kade / 3:20 (record) | Glass / Nova Kade / 3:20 (record) | **wrong** | brackets are thrown away, so the explicit remix passes for the explicit twin of the song, which loses 0.50 for it |
| Nova Kade - Glass | Glass (Kilo Remix) [E] / Nova Kade / 3:24 (record) | Glass / Nova Kade / 3:24 (record) | **wrong** | explicit earns 0.30 where the song is known to be, more than remix costs |

### Sped up or slowed

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | said, and shorter |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | said, and longer |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | nightcore costs 0.20 |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | more than 30 s off is left out |
| Nova Kade - Glass | Nova Kade - Glass / Fast Songs / 2:31 | Nova Kade - Glass / Nova Kade / 3:20 | **wrong** | with no length known the artist's own channel earns nothing; then plays decide |

### Karaoke

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | karaoke costs 0.40 |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | originally performed costs 0.40 |
| Nova Kade - Glass | Glass (In the Style of Nova Kade) / Party Tracks / 3:20 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | in the style of is not a known word, and a bare title earns 0.30 |
| Nova Kade - Glass | Glass (Nova Kade Backing Track) / Party Tracks / 3:20 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | backing track is not a known word, and a bare title earns 0.30 |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | instrumental costs 0.20 |

### Same title

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | the artist is worth 0.30 |
| Nova Kade - Glass | Glass / Otto Lind / 3:21 (record) | none of them | **wrong** | with the song nowhere, another of its title and length is taken, and kept for the month |
| Ren - Glass | Glass / Karen Lowe / 3:20 | Ren - Glass (Official Audio) / Ren / 3:20 | **wrong** | a short artist's name is found inside another's (Ka-ren) |
| Nova Kade - Glass | Glass House / Nova Kade / 3:19 (record) | Glass / Nova Kade / 3:20 (record) | **wrong** | a longer title holding the words counts as the whole title; then plays decide |
| Nova Kade - Glass | Glass Pt. 2 / Nova Kade / 3:18 (record) | Glass / Nova Kade / 3:20 (record) | **wrong** | a longer title holding the words counts as the whole title; then plays decide |
| Nova Kade - Stay With Me | Stay / Nova Kade / 3:21 (record) | Stay With Me / Nova Kade / 3:20 (record) | **wrong** | everything from with on is cut off the title |
| Nova Kade - Glass | Glass (Nova's Version) / Nova Kade / 3:21 (record) | Glass / Nova Kade / 3:20 (record) | **wrong** | a new recording is said in brackets, which are thrown away |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | demo costs 0.15 |

### Long and short

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade - Glass (Lyrics) / Lyric Corner / 3:20 | the same | right | meant so: the video is cut 21 s longer than the record |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | extended costs, and so does the length |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | radio edit costs 0.35 |
| Nova Kade - Glass | Glass / Nova Kade / 5:40 (record) | the same | right | the length tells them apart |
| Nova Kade - Glass | Nova Kade - Glass (full) / Vinyl Nights / 4:02 | Glass / Nova Kade / 3:20 (record) | **wrong** | the catalogue's length is 45 s off the record's: the official one is left out whole |

### After a dash

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass - 2011 Remaster | Nova Kade - Glass 2011 Remaster / Vinyl Nights / 3:26 | Glass (2011 Remaster) / Nova Kade / 3:20 (record) | **wrong** | one word of three is found in the official title: left out |
| Nova Kade - Glass House - Remastered 2011 | Nova Kade - Glass House remastered, louder / Vinyl Nights / 3:26 | Glass House / Nova Kade / 3:20 (record) | **wrong** | two words of four are found in the official title: left out |
| Nova Kade - The Long Way Home - Remastered 2011 | The Long Way Home / Nova Kade / 3:20 (record) | the same | right | a long title survives: four words of six |
| Nova Kade - Glass - Single Version | Nova Kade - Glass (Live) / Nova Kade / 4:30 | Glass / Nova Kade / 3:20 (record) | **wrong** | nothing fits, so YouTube's first is played, whatever it is |
| Nova Kade - Glass - From "Dust" | Nova Kade - Glass (from Dust) reaction / Two Guys React / 9:12 | Glass (From "Dust") / Nova Kade / 3:20 (record) | **wrong** | nothing fits, so YouTube's first is played, whatever it is |
| Nova Kade - Glass (2011 Remaster) | Glass (2011 Remaster) / Nova Kade / 3:20 (record) | the same | right | the same words in brackets do no harm |

### Explicit or clean

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Glass [E] / Nova Kade / 3:20 (record) | the same | right | the mark decides |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | the mark decides |
| Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | another's explicit record stays behind |

### Names

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Juno X - Glass | Glass (Juno X) / Vinyl Nights / 3:20 | Juno X - Glass (Official Audio) / Juno X / 3:20 | **wrong** | everything from x on is cut off the upload's title, the song's name with it: left out |
| Sleep With Owls - Glass | Glass (Sleep With Owls) / Vinyl Nights / 3:20 | Sleep With Owls - Glass (Official Audio) / Sleep With Owls / 3:20 | **wrong** | everything from with on is cut off the upload's title: left out |
| Nova Kade, Mia Rowe - Glass | Nova Kade & Mia Rowe - Glass (Lyrics) / Lyric Corner / 3:20 | Nova Kade x Mia Rowe - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | everything from x on is cut off the upload's title: left out |
| Édith Olé - Canción | Edith Ole - Cancion (Official Audio) / Edith Ole / 3:20 | the same | right | accents are read as plain letters |
| A$H Rowe - Glass | ASH Rowe - Glass (Official Audio) / ASH Rowe / 3:20 | the same | right | signs are read as letters |
| Live Wire - Glass | Live Wire - Glass (Official Audio) / Live Wire / 3:20 | the same | right | the band's own name is no live take |

### Other scripts

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| 青空バンド - 夜明け | 夜明け / 青空バンド / 3:20 (record) | the same | right | written alike on both sides |
| Aozora Band - Yoake | Yoake - Aozora Band (violin) / Strings at Night / 3:20 | 青空バンド「夜明け」Official Audio / Aozora Band / 3:20 | **wrong** | the official title is in another script: left out, and the cover in plain letters is all that is left |
| Северный Ветер - Звезда | Северный Ветер - Звезда (Official Audio) / Северный Ветер / 3:20 | the same | right | written alike on both sides |
| Severny Veter - Zvezda | Severny Veter - Zvezda (cover) / Otto Lind / 3:20 | Северный Ветер - Звезда (Official Audio) / Severny Veter / 3:20 | **wrong** | the official title is in another script: left out, and the cover is all that is left |
| 밤하늘 - 유리 | 밤하늘 - 유리 (Official Audio) / 밤하늘 / 3:20 | the same | right | written alike on both sides |
| Nova Kade - Glass | Nova Kade - Glass / Nova Kade / 3:20 | the same | right | cover is only known in English, but the artist's own channel earns 0.10 |

### Time of the decision

| Song | Chosen now | Should be | Today | Why |
|---|---|---|---|---|
| Nova Kade - Glass | Nova Kade Glass hq / Vinyl Nights / 3:20 | none of them | **wrong** | YouTube Music gave no answer that once, and the fan's copy is kept for the month |
| Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | the same song with YouTube Music's answer there |

## Further regression guard lists (made up, baseline before prototype)

56 further made-up songs (artists included), written before touching the matcher to guard
against regressions from causes 1 and 2. 43 of 56 are right today, 13 are wrong today.
Together with the 12 real recorded songs (7 right, 5 wrong) and the 67 original made-up
songs (35 right, 32 wrong) above, the full baseline is **85 of 135 right** (50 wrong).

| Kind | Song | Chosen at baseline | Should be | Baseline | Why |
|---|---|---|---|---|---|
| dash: other recording | Nova Kade - Glass - Live | Nova Kade - Glass - Live / Nova Kade / 3:20 | the same | right | live after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Acoustic | Nova Kade - Glass - Acoustic / Nova Kade / 3:20 | the same | right | acoustic after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Demo | Nova Kade - Glass - Demo / Nova Kade / 3:20 | the same | right | demo after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Instrumental | Nova Kade - Glass - Instrumental / Nova Kade / 3:20 | the same | right | instrumental after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Sped Up | Nova Kade - Glass - Sped Up / Nova Kade / 2:50 | the same | right | sped up after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Nova's Version | Nova Kade - Glass - Nova's Version / Nova Kade / 3:20 | the same | right | re-recording after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Club Mix | Nova Kade - Glass - Club Mix / Nova Kade / 3:20 | the same | right | named mix after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - Radio Edit | Nova Kade - Glass - Radio Edit / Nova Kade / 3:20 | the same | right | named edit after dash must keep full weight |
| dash: other recording | Nova Kade - Glass - 2019 Mix | Nova Kade - Glass - 2019 Mix / Nova Kade / 3:20 | the same | right | year mix without mono/stereo must keep full weight |
| dash: other recording | Nova Kade - Glass - Live Remastered | Nova Kade - Glass - Live Remastered / Nova Kade / 3:20 | the same | right | mixed live and remastered tail must keep full weight |
| dash: real title | Nova Kade - Part One - The Fall | Part One - The Fall / Nova Kade / 3:20 (record) | the same | right | real dash title must stay whole |
| dash: real title | Nova Kade - Alpha - Omega | Alpha - Omega / Nova Kade / 3:20 (record) | the same | right | short real dash title must stay whole |
| dash: real title | Nova Kade - Remastered | Remastered / Nova Kade / 3:20 (record) | the same | right | title that is the word remastered stays whole |
| dash: real title | Nova Kade - Mono | Mono / Nova Kade / 3:20 (record) | the same | right | title that is the word mono stays whole |
| dash: real title | Nova Kade - Spider-Man | Spider-Man / Nova Kade / 3:20 (record) | the same | right | intra-word hyphen stays whole |
| dash: real title | Nova Kade - Stereo Hearts | Stereo Hearts / Nova Kade / 3:20 (record) | the same | right | title holding the word stereo stays whole |
| dash: real title | Nova Kade - Odyssey - 2001 | Odyssey - 2001 / Nova Kade / 3:20 (record) | the same | right | bare year after dash is not an edition |
| dash: edition | Nova Kade - Glass - Mono Mix | Nova Kade - Glass Mono Mix fan / Vinyl Nights / 3:25 | Glass / Nova Kade / 3:20 (record) | **wrong** | mono mix after dash rules out the label record |
| dash: edition | Nova Kade - Glass - Stereo Mix | Nova Kade - Glass Stereo Mix fan / Vinyl Nights / 3:25 | Glass / Nova Kade / 3:20 (record) | **wrong** | stereo mix after dash rules out the label record |
| dash: edition | Nova Kade - Glass - Remastered | Nova Kade - Glass Remastered HQ / Vinyl Nights / 3:25 | Glass / Nova Kade / 3:20 (record) | **wrong** | yearless remastered after dash rules out the label record |
| dash: edition | Nova Kade - Glass - Album Version | Nova Kade - Glass Album Version / Vinyl Nights / 3:25 | Glass / Nova Kade / 3:20 (record) | **wrong** | album version after dash rules out the label record |
| dash: edition | Nova Kade - Alpha - Omega - Remastered 2011 | Nova Kade - Alpha Omega Remastered 2011 / Vinyl Nights / 3:26 | Alpha - Omega / Nova Kade / 3:20 (record) | **wrong** | only the trailing edition is stripped, keeping the real dash |
| covers on big channels | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | labelled cover on big channel loses to official audio |
| covers on big channels | Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | acoustic cover loses to label record |
| covers on big channels | Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | uncredited big-channel upload loses to label record |
| covers on big channels | Nova Kade - Glass | Glass (Nova Kade) / Sound Lounge / 3:20 | Glass / Nova Kade / 3:20 (record) | **wrong** | unlabelled cover on big channel under bare title earns 0.30 over label record |
| karaoke extra | Nova Kade - Glass | Nova Kade - Glass / Nova Kade / 3:20 | the same | right | karaoke on big channel loses to artist channel |
| karaoke extra | Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | karaoke topic record loses to artist record |
| karaoke extra | Nova Kade - Glass - Remastered 2011 | Nova Kade - Glass (Karaoke Version) Remastered 2011 / Sing King / 3:20 | Glass / Nova Kade / 3:20 (record) | **wrong** | karaoke repeating remastered 2011 wins when label record is ruled out |
| lengths | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | 15 s longer official video loses to exact-length official audio |
| lengths | Nova Kade - Glass | Glass / Nova Kade / 5:40 (record) | the same | right | short edit >30 s off is left out |
| lengths | Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | 8 s off bare title loses to exact-length label record |
| lengths | Nova Kade - Glass - Remastered 2011 | Nova Kade - Glass (Official Video) / Nova Kade / 3:20 | Glass / Nova Kade / 5:40 (record) | **wrong** | nothing fits by raw dash title so blind guess takes 3:20 over 5:40 record |
| other scripts extra | 青空バンド - 夜明け | 夜明け (青空バンド) / Fan Channel / 3:20 | 夜明け / 青空バンド / 3:20 (record) | **wrong** | bare non-Latin title on fan channel earns 0.30 over label record |
| other scripts extra | 青空バンド - 夜明け - 2019 Remaster | 青空バンド - 夜明け 2019 Remaster / Fan Channel / 3:25 | 夜明け / 青空バンド / 3:20 (record) | **wrong** | English remaster suffix after CJK title rules out label record |
| other scripts extra | 青空バンド - 夜明け - ライブ | 青空バンド - 夜明け - ライブ / 青空バンド / 3:20 | the same | right | Japanese live suffix after dash is not in edition list |
| other scripts extra | 밤하늘 - 유리 | 유리 / 밤하늘 / 3:20 (record) | the same | right | Korean label record beats official audio |
| explicit or clean extra | Nova Kade - Glass | Glass [E] / Nova Kade / 3:20 (record) | the same | right | explicit record beats web bare title and clean twin |
| explicit or clean extra | Nova Kade - Glass | Glass / Nova Kade / 3:20 (record) | the same | right | clean record beats explicit twin and official audio |
| explicit or clean extra | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | clean upload loses to unedited official audio |
| explicit or clean extra | Nova Kade - Glass - Remastered 2011 | Nova Kade - Glass Remastered 2011 / Vinyl Nights / 3:20 | Glass [E] / Nova Kade / 3:20 (record) | **wrong** | remaster dash rules out explicit and clean records alike |
| several artists | Nova Kade, Mia Rowe - Glass | Glass / Nova Kade & Mia Rowe / 3:20 (record) | the same | right | multi-artist label record beats official audio |
| several artists | Nova Kade, Mia Rowe, Otto Lind - Glass | Glass / Otto Lind / 3:20 (record) | the same | right | third credited artist still counts as label record |
| several artists | Nova Kade & Mia Rowe - Glass | Nova Kade & Mia Rowe - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | official audio beats higher-played fan lyrics |
| several artists | A$H Rowe, Mia Rowe - Glass | ASH Rowe - Glass (Lyrics) / Lyric Corner / 3:20 | ASH Rowe - Glass / ASH Rowe / 3:20 | **wrong** | plain-spelled artist channel misses artist-channel bonus today so higher-played fan lyrics win |
| wrong label edition | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | label remix record loses to studio official audio |
| wrong label edition | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | label instrumental record loses to studio official audio |
| wrong label edition | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | label radio edit record loses to studio official audio |
| wrong label edition | Nova Kade - Glass | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | the same | right | long label live record is left out for length |
| no official upload | Nova Kade - Glass | Nova Kade - Glass (Lyrics) / Lyric Corner / 3:20 | the same | right | lyric copy beats fan live cam |
| no official upload | Nova Kade - Glass | Nova Kade - Glass (Lyrics) / Lyric Corner / 3:20 | the same | right | lyric copy beats cover |
| no official upload | Nova Kade - Glass | Nova Kade - Glass (Lyrics) / Lyric Corner / 3:20 | the same | right | lyric copy beats sped-up upload |
| no official upload | Nova Kade - Glass | Nova Kade - Glass (HQ) / Vinyl Nights / 3:20 | the same | right | exact-length fan copy beats 15 s longer fan copy |
| no official upload | Nova Kade - Glass | Nova Kade - Glass / Vinyl Nights / 3:20 | the same | right | higher-played fan copy wins when no official upload exists |
| official or cover extra | Nova Kade - Glass | Glass (Live) / Nova Kade / 3:20 | Nova Kade - Glass (Official Audio) / Nova Kade / 3:20 | **wrong** | live take with bare title after brackets earns 0.30 and beats studio official audio |
| official or cover extra | Nova Kade - Glass | Glass / Nova Kade / 3:20 | the same | right | bare title on artist channel beats higher-played fan lyrics |

## Possible fixes, smallest first

None of these has been made. Whoever makes one will see the test set name every song that
moves.

| | Fix | Helps | Risk |
|---|---|---|---|
| 1 | Give the matcher the tidied title the window already uses (`versions::release_of`), for comparing only | Cause 1 | Small. A wanted "- Live at …" or "- X Remix" must keep its words, or the studio take wins |
| 2 | Keep a choice made without YouTube Music's answer for a day, not a month | Cause 5 | Small. A few more searches |
| 3 | Cut an upload's title at " x ", " with ", " feat" only after the song's name | Cause 3 | Small to medium. Some "feat." titles compare differently |
| 4 | Give the bare-title points only on the artist's own or the label's channel, or raise the label's record and the artist's channel to match | Cause 2 | Medium. Changes the weights: good copies of songs with no official upload lose points |
| 5 | If the wanted title has brackets that name a version, look for them | Cause 4 | Medium. Catalogues word the same version differently |
| 6 | More warning words, whole-word artist names | Cause 6 | Medium. Each word also hits honest titles ("Ao Vivo" is also an album) |
| 7 | Show the score's reasons in the window ("chosen because …") | Understanding, not the choice | None for the choice |

**Recommendation:** 1 and 2 first. They need no new weights, and with the tidied
titles the two real cases of cause 1 no longer play a fan's copy or a cut single: "Heroes"
comes out right, Queen as an upload on the band's own channel (the table's second row). Not
measured: 1 itself, which nobody has built.

Choices already kept would stay for up to a month unless `MATCHER` ("m4") is raised, which
makes every library look again: many lookups at once, so it should go at the pace of the
background allowance.

## What is real, what is made up, and what is not known

- **Real:** 7 lists, asked once on 2026-12-20 (14 lookups), in
  `tests/fixtures/match-audit-recorded.json`. Channels that are neither the artist's nor
  matter to the score are renamed "Uploader N". Where a list is tried with a second
  wording, it is *the same list*: YouTube might have answered that wording otherwise.
- **Made up:** 67 songs, artists included. They show what the matcher does with such a
  list, **not** how often such lists occur.
- **Not known:** how many songs of a real library are affected. The share of wrong ones in
  the table says nothing about it, as the cases were chosen to find faults.

The table is printed by
`cargo test --release match_audit -- --ignored --nocapture`.

## Prototype: causes 1 and 2 (narrowed after regression review)

A narrowed prototype in `src/youtube.rs` (`fit_scored`, `split_edition`, `is_edition_tail`,
`strip_channel_suffix`, `brackets_clean`, `is_exact_song_title`) addresses causes 1 and 2
while closing the P1-A, P1-B, P2-A, and P2-B regressions found in the first prototype.

### What changed

1. **Edition-only dash tails with edition preference (cause 1, P2-A, P2-B):**
   - `split_edition` strips trailing spaced-dash segments (`" - "`, `" – "`, `" — "`) only
     when `is_edition_tail` matches every token against a closed list (`remaster`,
     `remastered`, `mono`, `stereo` with closed qualifiers or 4-digit years `1900..=2099`,
     plus exact `album version`, `single version`, `original version`, `original master`).
   - It never strips when a live, acoustic, remix, or other take qualifier remains in the
     head (`has_take_qualifier`), so `"Song - Live - 2011 Remaster"` stays whole.
   - When an edition tail is stripped, a clean exact-title candidate whose raw title names
     the wanted edition earns a preference bonus (`+0.20` on official/Topic channels,
     `+0.05` on fan uploads), so Mono / Single Version / specific remaster years stay
     preferred over plain or different-year records while plain records are accepted when
     the exact edition is absent.
   - `same_recording` calls `fit_scored(..., strip_edition = false)`, so search-list
     deduplication stays unchanged and does not fold Mono/Stereo or Single/Album editions.
2. **Scoped bare-title bonus and exact-title Topic guard (cause 2, P1-A, P1-B):**
   - The unguarded `+0.30` bare-title bonus for any credited channel is replaced with a
     `+0.20` bonus strictly for clean studio uploads with an exact bare title, clean
     brackets, and length within 3 s on the artist's own channel (including `"<Artist> Official"`,
     `"<Artist> Official Channel"`, `"VEVO"`, plain-spelled names, and CJK `"<Artist> Official"`).
     Because `+0.20 < +0.25` (Topic) and `+0.20 > +0.10` (Official Video / Official Audio),
     the label's Topic record wins when YouTube Music answers, and the label/artist's
     bare-title art track still wins when YouTube Music is silent (P1-A).
   - The label's Topic `+0.25` bonus is granted only for clean studio records matching the
     song's own exact title (without `" with "` / `" x "` truncation) with clean brackets
     and within 3 s of the wanted length (`+0.18` when >3 s off, so an exact-length own
     studio art track stays ahead of an off-length re-recording). The `+0.10` official /
     artist-channel bonus allows official/MV/quote/pipe/collab title formats of the same
     song while blocking strictly longer different songs (which trail by `0.11`).
   - `same_recording` calls `fit_scored(..., strip_edition = false)`, so search-list
     deduplication stays unchanged for Mono/Stereo and Single/Album editions (and no longer
     folds a `(Clean)` Topic twin into the unedited record).
   - When `Mark::Explicit` is wanted, an explicit-titled upload on the artist's own channel
     earns `+0.10` (still below a badged `[E]` Topic record).

### Results across the tested sets (no regressions in the tested tables or 3-way replays)

These counts apply strictly to the 158 tested cases and 36 three-way recorded replays
below — not to live libraries at large.

| Set | List type | `c327c3f` | Prototype | Delta |
|---|---|---|---|---|
| Recorded — as recorded (12) | Real (2026-12-20) | 7 / 12 | **12 / 12** | +5, 0 worse |
| Recorded — YouTube Music silent (12) | Real (2026-12-20) | 8 / 12 | **11 / 12** | +3, 0 worse |
| Recorded — expected record removed (12) | Real (2026-12-20) | 7 / 12 | **12 / 12** | +5, 0 worse |
| Original audit (67) | Made up | 35 / 67 | **50 / 67** | +15, 0 worse |
| Further guards (56) | Made up | 43 / 56 | **56 / 56** | +13, 0 worse |
| Audit regression guards (23) | Made up (all right at `c327c3f`) | 23 / 23 | **23 / 23** | 0 worse |
| **Total single-way cases (158)** | **12 real + 146 made up** | **108 / 158** | **141 / 158** | **+33, 0 worse** |

#### Changed choices across the 36 three-way recorded replays

| Song | Replay | `c327c3f` | Prototype | Assessment |
|---|---|---|---|---|
| Queen - Bohemian Rhapsody - Remastered 2011 | As recorded | `vDHZzfY5A2o` (fan 4K) | `BSTsnWoslP4` (label record) | Better |
| Queen - Bohemian Rhapsody - Remastered 2011 | YTM silent | `vDHZzfY5A2o` (fan 4K) | `0TF3hFevWE8` (Queen Official 5:55) | Better |
| Queen - Bohemian Rhapsody - Remastered 2011 | Expected removed | `vDHZzfY5A2o` (fan 4K) | `0TF3hFevWE8` (Queen Official 5:55) | Better |
| Queen - Bohemian Rhapsody | As recorded | `0TF3hFevWE8` (40K upload) | `BSTsnWoslP4` (label record) | Better |
| The Beatles - Here Comes The Sun - Remastered 2009 | Expected removed | `2Vv5pkwpFzk` (2019 Mix) | `xUNqsfFUwhY` (2009 Remaster, web) | Better |
| David Bowie - "Heroes" - 2017 Remaster | As recorded | `44FId4BpMx0` (3:36 guess) | `YLp2cW7ICCU` (6:12 record) | Better |
| David Bowie - "Heroes" - 2017 Remaster | YTM silent | `44FId4BpMx0` (3:36 guess) | `6JCfWVV3SX0` (6:12 2017 Remaster) | Better |
| David Bowie - "Heroes" - 2017 Remaster | Expected removed | `44FId4BpMx0` (3:36 guess) | `6JCfWVV3SX0` (6:12 2017 Remaster) | Better |
| David Bowie - "Heroes" | YTM silent | `R5n0nfZ_9kg` (Heroes / "Helden") | `GIKehChI__k` (English album 6:11) | Better |
| David Bowie - "Heroes" | Expected removed | `R5n0nfZ_9kg` (Heroes / "Helden") | `GIKehChI__k` (English album 6:11) | Better |
| Michael Jackson - Billie Jean | As recorded | `p1ct1plRUtw` (6.2M upload) | `Kr4EQDVETuA` (Thriller record) | Better |
| Michael Jackson - Billie Jean | Expected removed | `Kr4EQDVETuA` (web 442M) | `7CTJcHjkq0E` (HIStory record, 3.5B) | Same recording |
| Journey - Don't Stop Believin' (2022 Remaster) | As recorded | `PIFUWHvSixw` (195M upload) | `mM3Vmn4pdog` (2022 record) | Better |
| Journey - Don't Stop Believin' - 2022 Remaster | YTM silent | `1k8craCGpgs` (journey 4:11) | `PIFUWHvSixw` (journey 4:11) | Same recording |
| Journey - Don't Stop Believin' - 2022 Remaster | Expected removed | `_2JmghTq12E` (1981 Live) | `PIFUWHvSixw` (journey 4:11 studio) | Better |

All other 21 of 36 recorded replays stayed identical to `c327c3f`, including `Billie Jean`
(YTM silent -> `Kr4EQDVETuA`), `Queen - Bohemian Rhapsody` (YTM silent & expected removed
-> `0TF3hFevWE8`), and `Journey - Don't Stop Believin' (2022 Remaster)` (expected removed
-> `PIFUWHvSixw`).

### Kept choices, hand picks, and storage-duration proposal

- **Kept choices (30 days):** Nothing is cleared and `match_name` (`match5`), `MATCHER`
  (`"m4"`), and the 720-hour cache duration are unchanged in this prototype.
- **Hand picks (`.pick`):** Never change (`ensure_as`, `recheck_now`, `chosen`).
- **Proposal (words only, not implemented):** Keep matches made when YouTube Music returned
  no rows (`rows.is_empty()`) for **24 hours** instead of 720 hours (30 days), so transient
  YouTube Music outages heal within a day without penalising normal matches.

### 300-song blind-labeled real corpus verification

`scripts/record-match-corpus.py` recorded 300 real YouTube + YouTube Music lists across
the 7 groups (`no_official_upload` 60, `classic_rock_editions` 50, `current_pop` 45,
`short_or_common_artist` 40, `explicit_and_clean` 35, `not_english` 35,
`own_channel_live_and_clips` 35), with all 300 entries blind-labeled and frozen
(`labeled_before_match: true`) before scoring either matcher. Note that the follow-up
refinements below were validated against this same 300-song set (in-sample for those
refinements) plus independent out-of-table regression guards.

1. **Missing YouTube Music clean twin (`Mark::Clean`):** when YouTube Music's `songs` list
   omits the clean twin but YouTube's web search returns a distinct unbadged clean studio
   art track on the artist's own channel (or a bare-title exact-length art track on a legacy
   `<Artist>Music`/`<Artist>VEVO` handle, without granting own-channel score to fan handles),
   the explicit `[E]` record is penalized (`-0.35`, or `-0.15` when a YTM twin is present);
   web uploads that explicitly name `"explicit"` in their title are penalized (`-0.25`) for
   clean queries.
2. **Dash-vs-bracket qualifiers, `with`/`x` titles, and bilingual Topic titles (`is_exact_song_title`):**
   exact-title and bare-title matching no longer truncate at `" with "` or `" x "` (so
   `"Stay With Me"` and `"Dancing With Myself"` never collapse to `"Stay"` or `"Dancing"`),
   non-edition qualifiers written with a dash (`"Song - 2021 Mix"`, `"Song - Single Edit"`,
   `"Song - B-side"`) match bracketed Topic titles (`"Song (2021 Mix)"`), and non-Latin
   titles with a Latin transliteration tail (`"白日 - Hakujitsu"`) match while blocking
   non-studio version tails (`off vocal`, `ver`, `tv size`, `short`, `inst`, `minus one`,
   `backing`, `game size`, `anime size`, `without vocals`).
3. **Provenance brackets, Mono/Stereo conflict, and conditional live Topic credit:**
   `brackets_clean` allows soundtrack provenance tags (`"(From \"...\" Soundtrack)"`) with no
   non-studio words and rejects conflicting `(Mono)`/`(Stereo)` tags. An exact-title live-only
   Topic record receives `+0.14` only when no clean studio candidate of the same song exists
   (or full `+0.25` when the query asks for live), so a studio fan upload always beats an
   unrequested live Topic record; on corpus #271 (*Nirvana - The Man Who Sold The World*,
   where the query omitted `Live` and a fan upload omitted `(Live)`), that moves the pick
   from official MTV Unplugged Topic audio to a fan upload of the same 4:21 MTV Unplugged
   recording (still `ok` in the frozen blind labels, counted honestly as 1 quality downgrade
   below).

| Corpus mode (300 blind-labeled real songs) | `c327c3f` ok | Prototype ok | Delta | Strict `should` | Changed / edge-case audit |
|---|---:|---:|---:|---:|---|
| **As recorded (Web + YTM Songs)** | 276 / 300 (92.0%) | **290 / 300 (96.7%)** | **+14** | 231 → 271 (+40) | 49 changed: **28 Better, 20 Same recording, 1 Worse** (`#271` official live → fan upload of same 4:21 Unplugged take; 0 `ok → wrong`) |
| YouTube Music silent (Web only) | 243 / 300 (81.0%) | **260 / 300 (86.7%)** | **+17** | 56 → 59 (+3) | 1 fan-vs-fan `ok → wrong` (`#83`); all 6 official/MV picks restored and `#172` fixed |
| Expected record removed from YTM | 236 / 300 (78.7%) | **257 / 300 (85.7%)** | **+21** | 51 → 45 (−6) | 2 `ok → wrong` (`#83` fan remaster, `#215` unbadged Web vs unbadged clean YTM when `[E]` is removed); `#33` and `#212` fixed |

## Matcher "m5": the artist's own upload before the catalogue's

A record made clean is only *missing* the explicit mark, exactly as a record with nothing
to clean is. When YouTube Music does not list the explicit twin beside it, nothing in the
answer says it is the cleaned-up one, and `+0.25` (or `+0.20` for the same audio listed by
YouTube's search on the artist's channel) put it ahead of "Official Audio" at `+0.10`.

`official::ahead` adds, after all else is scored:

| The artist's own upload | Length from the record's | Added |
|---|---|---|
| Official audio, visualizer, lyric video | within 3 s, or not known | +0.70 |
| The same | within 10 s | +0.45 |
| Music video | within 3 s | +0.55 |
| Music video of an explicit song, no explicit record listed | within 10 s | +0.40 |
| Anything longer, a trailer, another take, a bare title (the catalogue's copy) | | nothing |

A song wanted clean gets none of this while its explicit twin is listed. Choices written
down in the tables above that moved on purpose: the Korean record and the record of several
artists (now the official audio), a bare title on the artist's channel (now their official
video), a bilingual record against a video of the same length (now the video), and Billie
Jean, recorded for real, which now takes his own video at the record's length. One case known
wrong came right ("En Vivo" against the official audio).
