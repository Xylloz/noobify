//! A song's vibe: one of a set of hand-made palettes, each with a feeling, chosen
//! for the song from what is known about it: the colours of its cover, its key and
//! tempo, the kind of music its artist makes, and how hard it actually plays. Then,
//! while it plays, the colours breathe with it: quiet stretches sink into the
//! palette's deep end, choruses and drops rise into its bright one.
//!
//! The cover is one voice among several, not the decider: browns, tans and greys
//! (skin, wood, old photos) count as no colour at all, and orange and yellow, which
//! covers are full of, count for less than other colours. Nothing here costs more
//! than a few sums a frame; the only lookup is one search per artist, ever.
//!
//! The visualiser, its glow and companion panels (through the local feed) all take
//! their colours from here, so they agree. The app's own accents stay the theme's.

use crate::Locked;
use eframe::egui::Color32;
use std::sync::Mutex;
use std::time::Instant;

/// One palette: its name, what it feels like, four colours from its deep end to its
/// flare, where it sits for energy and mood (0 to 1 each), and how much it suits
/// each family of sound in `dig::FAMILIES` (funk & soul, jazz, rock & psych,
/// electronic, hip-hop, folk & roots, pop). The suiting is only a lean: any vibe can
/// meet any song.
pub struct Vibe {
    pub name: &'static str,
    pub feel: &'static str,
    /// Deep, main, bright, flare.
    pub colors: [Color32; 4],
    pub energy: f32,
    pub valence: f32,
    pub suits: [f32; 7],
    /// For greyish covers: a vibe of little colour fits a picture of little colour.
    pub muted: bool,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const VIBES: [Vibe; 26] = [
    Vibe {
        name: "flamingo",
        feel: "hot pink into coral, loud and sweet",
        colors: [c(74, 10, 46), c(255, 45, 149), c(255, 111, 181), c(255, 138, 92)],
        energy: 0.8,
        valence: 0.85,
        suits: [0.4, 0.0, 0.0, 0.4, 0.2, 0.0, 0.9],
        muted: false,
    },
    Vibe {
        name: "velvet",
        feel: "wine and plum, late and close",
        colors: [c(60, 10, 36), c(168, 35, 94), c(224, 80, 142), c(255, 122, 184)],
        energy: 0.4,
        valence: 0.45,
        suits: [0.8, 0.3, 0.0, 0.1, 0.3, 0.0, 0.3],
        muted: false,
    },
    Vibe {
        name: "crimson",
        feel: "blood red and flame, fierce",
        colors: [c(42, 0, 8), c(208, 20, 46), c(255, 59, 78), c(255, 122, 60)],
        energy: 0.9,
        valence: 0.25,
        suits: [0.1, 0.0, 0.5, 0.1, 0.5, 0.0, 0.0],
        muted: false,
    },
    Vibe {
        name: "scarlet",
        feel: "red into violet, seductive",
        colors: [c(42, 4, 24), c(200, 16, 46), c(255, 45, 106), c(168, 60, 255)],
        energy: 0.6,
        valence: 0.4,
        suits: [0.6, 0.2, 0.2, 0.3, 0.5, 0.0, 0.3],
        muted: false,
    },
    Vibe {
        name: "ember",
        feel: "red-orange, amps turned up",
        colors: [c(58, 12, 6), c(224, 64, 28), c(255, 122, 48), c(255, 179, 64)],
        energy: 0.8,
        valence: 0.45,
        suits: [0.3, 0.0, 0.8, 0.0, 0.1, 0.1, 0.0],
        muted: false,
    },
    Vibe {
        name: "sunset",
        feel: "orange, magenta and purple, the sky on fire",
        colors: [c(42, 12, 48), c(255, 106, 44), c(255, 61, 127), c(155, 77, 255)],
        energy: 0.65,
        valence: 0.7,
        suits: [0.5, 0.1, 0.1, 0.3, 0.2, 0.1, 0.6],
        muted: false,
    },
    Vibe {
        name: "citrus",
        feel: "lemon and lime, sharp and sunny",
        colors: [c(42, 42, 4), c(245, 208, 0), c(198, 240, 0), c(255, 138, 0)],
        energy: 0.8,
        valence: 0.9,
        suits: [0.3, 0.0, 0.0, 0.3, 0.1, 0.1, 0.7],
        muted: false,
    },
    Vibe {
        name: "gold",
        feel: "gold and amber, a warm glow",
        colors: [c(58, 36, 0), c(240, 164, 0), c(255, 210, 63), c(255, 94, 58)],
        energy: 0.55,
        valence: 0.75,
        suits: [0.7, 0.5, 0.1, 0.0, 0.4, 0.3, 0.3],
        muted: false,
    },
    Vibe {
        name: "jungle",
        feel: "emerald and gold, humid and alive",
        colors: [c(4, 40, 26), c(16, 176, 100), c(63, 240, 140), c(242, 212, 60)],
        energy: 0.75,
        valence: 0.7,
        suits: [0.4, 0.1, 0.0, 0.4, 0.1, 0.3, 0.1],
        muted: false,
    },
    Vibe {
        name: "acid",
        feel: "neon green on black, a warehouse rave",
        colors: [c(6, 26, 6), c(57, 255, 20), c(166, 255, 0), c(0, 229, 255)],
        energy: 0.95,
        valence: 0.6,
        suits: [0.0, 0.0, 0.1, 0.9, 0.3, 0.0, 0.1],
        muted: false,
    },
    Vibe {
        name: "grove",
        feel: "moss and fern, daylight through leaves",
        colors: [c(20, 48, 26), c(63, 154, 74), c(127, 211, 106), c(216, 232, 90)],
        energy: 0.35,
        valence: 0.6,
        suits: [0.1, 0.2, 0.2, 0.0, 0.0, 0.9, 0.1],
        muted: false,
    },
    Vibe {
        name: "mint",
        feel: "mint and aqua, a cool breeze",
        colors: [c(6, 42, 38), c(31, 209, 160), c(111, 255, 210), c(90, 180, 255)],
        energy: 0.5,
        valence: 0.75,
        suits: [0.2, 0.2, 0.0, 0.4, 0.0, 0.2, 0.6],
        muted: false,
    },
    Vibe {
        name: "tide",
        feel: "deep sea into aqua, rolling",
        colors: [c(4, 32, 58), c(10, 134, 176), c(25, 211, 211), c(92, 255, 224)],
        energy: 0.55,
        valence: 0.55,
        suits: [0.1, 0.1, 0.0, 0.4, 0.1, 0.4, 0.2],
        muted: false,
    },
    Vibe {
        name: "neon",
        feel: "magenta and cyan, a club at two in the morning",
        colors: [c(34, 8, 62), c(240, 32, 200), c(32, 216, 255), c(138, 92, 255)],
        energy: 0.9,
        valence: 0.7,
        suits: [0.1, 0.0, 0.0, 0.9, 0.1, 0.0, 0.4],
        muted: false,
    },
    Vibe {
        name: "electric",
        feel: "electric blue, bright and sharp",
        colors: [c(4, 16, 74), c(20, 80, 255), c(63, 160, 255), c(0, 240, 255)],
        energy: 0.85,
        valence: 0.5,
        suits: [0.0, 0.0, 0.3, 0.8, 0.4, 0.0, 0.2],
        muted: false,
    },
    Vibe {
        name: "glacier",
        feel: "ice blue and lavender, still and open",
        colors: [c(20, 32, 80), c(74, 140, 240), c(140, 196, 255), c(180, 140, 255)],
        energy: 0.2,
        valence: 0.5,
        suits: [0.0, 0.2, 0.0, 0.4, 0.1, 0.2, 0.2],
        muted: false,
    },
    Vibe {
        name: "midnight",
        feel: "navy and moonlit blue, a cool night drive",
        colors: [c(5, 10, 36), c(31, 63, 153), c(79, 127, 224), c(127, 216, 255)],
        energy: 0.35,
        valence: 0.35,
        suits: [0.2, 0.7, 0.0, 0.3, 0.5, 0.1, 0.0],
        muted: false,
    },
    Vibe {
        name: "abyss",
        feel: "indigo and electric blue, deep and heavy",
        colors: [c(6, 8, 42), c(42, 46, 192), c(90, 108, 255), c(192, 64, 255)],
        energy: 0.75,
        valence: 0.25,
        suits: [0.0, 0.0, 0.3, 0.6, 0.4, 0.0, 0.0],
        muted: false,
    },
    Vibe {
        name: "ultraviolet",
        feel: "deep purple into UV pink, after dark",
        colors: [c(20, 4, 46), c(106, 28, 208), c(160, 76, 255), c(255, 60, 224)],
        energy: 0.7,
        valence: 0.45,
        suits: [0.0, 0.1, 0.3, 0.7, 0.5, 0.0, 0.2],
        muted: false,
    },
    Vibe {
        name: "lilac",
        feel: "lilac and orchid, dreamy",
        colors: [c(38, 18, 56), c(154, 92, 224), c(208, 140, 255), c(255, 138, 216)],
        energy: 0.3,
        valence: 0.65,
        suits: [0.3, 0.2, 0.1, 0.3, 0.0, 0.1, 0.6],
        muted: false,
    },
    Vibe {
        name: "dusk",
        feel: "violet into rose, the hour after sunset",
        colors: [c(32, 18, 62), c(122, 68, 192), c(224, 106, 168), c(255, 138, 122)],
        energy: 0.35,
        valence: 0.55,
        suits: [0.4, 0.1, 0.1, 0.3, 0.1, 0.1, 0.4],
        muted: false,
    },
    Vibe {
        name: "synth",
        feel: "pink, purple and blue, a retro night drive",
        colors: [c(18, 10, 58), c(255, 42, 138), c(138, 60, 255), c(41, 200, 255)],
        energy: 0.75,
        valence: 0.65,
        suits: [0.1, 0.0, 0.1, 0.8, 0.2, 0.0, 0.5],
        muted: false,
    },
    Vibe {
        name: "storm",
        feel: "slate and lightning violet, charged",
        colors: [c(18, 22, 40), c(68, 80, 138), c(138, 128, 240), c(168, 150, 255)],
        energy: 0.85,
        valence: 0.2,
        suits: [0.0, 0.0, 0.7, 0.4, 0.2, 0.0, 0.0],
        muted: false,
    },
    Vibe {
        name: "smoke",
        feel: "teal and slate with a glint of brass, a low-lit room",
        colors: [c(16, 38, 46), c(47, 138, 148), c(108, 200, 192), c(232, 184, 80)],
        energy: 0.3,
        valence: 0.4,
        suits: [0.3, 0.9, 0.0, 0.0, 0.1, 0.2, 0.0],
        muted: false,
    },
    Vibe {
        name: "ash",
        feel: "silver and charcoal with one cold red, stark",
        colors: [c(22, 22, 26), c(112, 112, 128), c(184, 184, 200), c(240, 48, 62)],
        energy: 0.6,
        valence: 0.2,
        suits: [0.0, 0.1, 0.5, 0.3, 0.4, 0.0, 0.0],
        muted: true,
    },
    Vibe {
        name: "haze",
        feel: "dusty mauve and sage, a slow afternoon",
        colors: [c(40, 32, 40), c(154, 112, 144), c(200, 168, 192), c(138, 192, 160)],
        energy: 0.2,
        valence: 0.45,
        suits: [0.3, 0.4, 0.0, 0.1, 0.4, 0.1, 0.0],
        muted: true,
    },
];

/// What a cover says, worked out from its thumbnail.
#[derive(Clone, Copy)]
pub struct Cover {
    /// How much each 10 degrees of hue stands out, summing to 1 (all zero for a
    /// cover with no real colour). Orange and yellow already count for less.
    pub hues: [f32; 36],
    /// How colourful it is, 0 (greys and browns) to 1.
    pub colourful: f32,
    /// How bright it is, 0 to 1.
    pub bright: f32,
}

/// Reads a cover's colours. Pixels with little colour, or the dull warm ones of skin,
/// wood and old paper, cast no vote.
pub fn read_cover(rgb: &[u8]) -> Cover {
    let mut hues = [0f32; 36];
    let (mut colour, mut light, mut n) = (0f32, 0f32, 0f32);
    for px in rgb.chunks_exact(3) {
        let [r, g, b] = [
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        ];
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = max - min;
        n += 1.0;
        light += (max + min) / 2.0;
        if chroma < 0.12 || max < 0.12 {
            continue;
        }
        let hue = if max == r {
            60.0 * ((g - b) / chroma).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / chroma + 2.0)
        } else {
            60.0 * ((r - g) / chroma + 4.0)
        };
        let sat = chroma / max;
        // Browns, tans and rust: warm, and either not very colourful or not bright.
        // Only a vivid, bright orange or yellow counts.
        let warm = (12.0..62.0).contains(&hue);
        if warm && (sat < 0.6 || max < 0.7) {
            continue;
        }
        let vote = chroma * chroma * if warm { 0.45 } else { 1.0 };
        hues[((hue / 10.0) as usize).min(35)] += vote;
        colour += chroma;
    }
    let total: f32 = hues.iter().sum();
    if total > 0.0 {
        hues.iter_mut().for_each(|h| *h /= total);
    }
    let n = n.max(1.0);
    Cover {
        hues,
        colourful: (colour / n * 3.0).min(1.0),
        bright: light / n,
    }
}

/// The hue of a colour, in degrees, and how colourful it is (0 to 1).
fn hue_of(c: Color32) -> (f32, f32) {
    let [r, g, b] = [
        c.r() as f32 / 255.0,
        c.g() as f32 / 255.0,
        c.b() as f32 / 255.0,
    ];
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let chroma = max - min;
    if chroma < 1e-3 {
        return (0.0, 0.0);
    }
    let hue = if max == r {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    (hue, chroma / max)
}

/// How well a cover's colours meet a vibe's main and bright colours, 0 to about 1.
fn meets(cover: &Cover, vibe: &Vibe) -> f32 {
    vibe.colors[1..3]
        .iter()
        .map(|&col| {
            let (hue, sat) = hue_of(col);
            let mut near = 0.0;
            for (i, h) in cover.hues.iter().enumerate() {
                let apart = ((i as f32 * 10.0 + 5.0 - hue).abs() % 360.0)
                    .min(360.0 - (i as f32 * 10.0 + 5.0 - hue).abs() % 360.0);
                near += h * (-(apart / 28.0).powi(2)).exp();
            }
            near * sat
        })
        .sum::<f32>()
}

/// Everything known about the playing song, and where its colours are now.
struct Song {
    uri: String,
    began: Instant,
    cover: Option<Cover>,
    /// (beats per minute, minor key).
    tempo: Option<(f32, bool)>,
    /// How much each family of sound fits, from the song's words and its artist.
    family: [f32; 7],
    /// The vibe now, the one it is fading from, and when the fade began.
    now: usize,
    was: usize,
    turned: Instant,
    /// The vibe's partner for this song, a neighbour on the colour wheel, and how far
    /// the colours have moved into it (0 to 1): choruses, drops and builds move in,
    /// verses come back, and a long stretch of one part sways between the two.
    alt: usize,
    shift: f32,
    /// How long the song has been in its present section, in seconds.
    held: f32,
    /// Whether it was looked at again once the song's real energy was heard.
    rethought: bool,
    // Loudness: quick, over a few seconds, over the song so far.
    quick: f32,
    slow: f32,
    mean: f32,
    heard: f32,
    /// How far into the bright end the colours are (0 to 1), and how loud it is.
    lift: f32,
    loud: f32,
    section: &'static str,
    low_lately: f32,
    bass_share: f32,
    /// When it was last heard.
    last: Instant,
    /// Its map, worked out ahead from the whole song, once ready.
    map: Option<crate::details::SongMap>,
    /// The song itself, for its genres to be read again as they are found (`regenre`).
    track: Option<crate::api::Track>,
    /// Its fine genres, as the feed tells them (see `labels`): none while unknown.
    genres: Vec<String>,
}

/// The setting, kept here so a frame need not read the settings file: whether the
/// visualiser follows the song's vibe.
pub static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The one vibe picked to keep (an index into `VIBES`), whatever plays; past the end
/// for each song's own.
static KEPT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Keeps the vibe called `name` for every song, still: no change between songs, no
/// rising and sinking with them. An unknown name (or none) gives each song its own.
pub fn keep(name: &str) {
    let at = VIBES.iter().position(|v| v.name == name).unwrap_or(usize::MAX);
    KEPT.store(at, std::sync::atomic::Ordering::Relaxed);
}

/// The vibe kept for every song, if one is.
pub fn kept() -> Option<&'static Vibe> {
    VIBES.get(KEPT.load(std::sync::atomic::Ordering::Relaxed))
}

/// The vibe the song playing has now, if any.
pub fn current() -> Option<&'static Vibe> {
    SONG.locked().as_ref().map(|s| &VIBES[s.now])
}

static SONG: Mutex<Option<Song>> = Mutex::new(None);
/// The vibes of the last few songs, newest last, so the next song tends to another.
static LATELY: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// The song's length and position, for its intro and outro.
static CLOCK: Mutex<(u32, u32)> = Mutex::new((0, 0));

fn hash(text: &str, salt: usize) -> f32 {
    let mut h: u64 = 1469598103934665603 ^ salt as u64;
    for b in text.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The best vibe for what is known about `s` so far, leaving out the vibes of the
/// last few songs as best it can.
fn choose(s: &Song, lately: &[usize]) -> usize {
    let scores = scores(s, lately);
    (0..VIBES.len())
        .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
        .unwrap_or(0)
}

/// How well each vibe fits what is known about `s` so far.
fn scores(s: &Song, lately: &[usize]) -> Vec<f32> {
    // Energy: from the tempo until the song has been heard for a while, then mostly
    // from how hard it really plays.
    let from_tempo = s
        .tempo
        .map(|(bpm, _)| ((bpm - 70.0) / 90.0).clamp(0.0, 1.0));
    let from_sound = (s.heard > 15.0).then(|| (s.mean * 2.2).clamp(0.0, 1.0));
    let energy = match (from_tempo, from_sound) {
        (Some(t), Some(h)) => 0.35 * t + 0.65 * h,
        (Some(t), None) => t,
        (None, Some(h)) => h,
        (None, None) => 0.5,
    };
    // Mood: a minor key and a dark, colourless cover pull it down.
    let mut valence = 0.5;
    if let Some((_, minor)) = s.tempo {
        valence += if minor { -0.15 } else { 0.12 };
    }
    let colourful = s.cover.map_or(0.5, |c| c.colourful);
    if let Some(c) = &s.cover {
        valence += (c.bright - 0.4) * 0.5 + (c.colourful - 0.4) * 0.3;
    }
    let valence = valence.clamp(0.0, 1.0);
    let family_total: f32 = s.family.iter().sum();
    VIBES
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mut score: f32 =
                -2.0 * ((energy - v.energy).powi(2) + (valence - v.valence).powi(2));
            if let Some(cover) = &s.cover {
                score += 1.4 * meets(cover, v) * colourful;
            }
            if v.muted {
                score += 0.35 * (1.0 - colourful) - 0.15;
            }
            if family_total > 0.0 {
                score += 0.8
                    * s.family
                        .iter()
                        .zip(&v.suits)
                        .map(|(f, w)| f * w)
                        .sum::<f32>()
                    / family_total;
            }
            // Spread the vibes: one heard in the last few songs is less likely again.
            if let Some(back) = lately.iter().rev().position(|&l| l == i) {
                score -= [0.7, 0.45, 0.25, 0.15][back.min(3)];
            }
            // A song's own lean, so two alike songs need not look alike.
            score += 0.25 * hash(&s.uri, i);
            score
        })
        .collect()
}

/// Picks the partner of `s`'s vibe: of those whose main colour sits a little round
/// the colour wheel from its own (far enough to be seen, near enough to blend), the
/// one that fits the song best.
fn pair(s: &mut Song, lately: &[usize]) {
    let scores = scores(s, lately);
    let (home, _) = hue_of(VIBES[s.now].colors[1]);
    let apart = |i: usize| {
        let d = (hue_of(VIBES[i].colors[1]).0 - home).abs() % 360.0;
        d.min(360.0 - d)
    };
    s.alt = (0..VIBES.len())
        .filter(|&i| i != s.now && !VIBES[i].muted && (35.0..=160.0).contains(&apart(i)))
        .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
        .unwrap_or((s.now + 1) % VIBES.len());
}

/// A song as nothing is known of it yet but its words.
fn fresh(uri: &str, family: [f32; 7]) -> Song {
    Song {
        uri: uri.to_owned(),
        began: Instant::now(),
        cover: None,
        tempo: None,
        family,
        now: 0,
        was: 0,
        turned: Instant::now(),
        alt: 0,
        shift: 0.0,
        held: 0.0,
        rethought: false,
        quick: 0.0,
        slow: 0.0,
        mean: 0.0,
        heard: 0.0,
        lift: 0.4,
        loud: 0.0,
        section: "intro",
        low_lately: 0.0,
        bass_share: 0.0,
        last: Instant::now(),
        map: None,
        track: None,
        genres: Vec::new(),
    }
}

/// A new song has started: its vibe is chosen from what is known now, and again as
/// its cover, tempo and artist come in.
///
/// Told of the song it already has (its cover is asked for again when the theme
/// changes), it keeps the vibe the song has.
pub fn song(track: &crate::api::Track) {
    if SONG.locked().as_ref().is_some_and(|s| s.uri == track.uri) {
        return;
    }
    let family =
        crate::dig::families_in(&format!("{} {} {}", track.name, track.album, track.artists));
    let mut s = fresh(&track.uri, family);
    s.track = Some(track.clone());
    let previous = SONG.locked().as_ref().map(|old| old.now);
    let lately = LATELY.locked().clone();
    s.now = choose(&s, &lately);
    pair(&mut s, &lately);
    s.was = previous.unwrap_or(s.now);
    LATELY.locked().push(s.now);
    {
        let mut lately = LATELY.locked();
        let extra = lately.len().saturating_sub(6);
        lately.drain(..extra);
    }
    *SONG.locked() = Some(s);
    // The artist's kind of music, looked up once per artist and remembered.
    let artist = track
        .credits
        .first()
        .map(|c| c.0.clone())
        .unwrap_or_else(|| {
            track
                .artists
                .split(',')
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned()
        });
    // Its genres, from what is kept here (nothing is asked): read off the window's
    // thread, and told to the feed at once when there are any (see `told`).
    let it = track.clone();
    crate::pool::spawn(move || {
        set_genres(&it.uri, genres_of(&it));
    });
    let uri = track.uri.clone();
    if artist.len() > 1 {
        crate::pool::spawn(move || {
            let found = crate::dig::artist_families(&artist);
            update(&uri, |s| {
                for (f, a) in s.family.iter_mut().zip(found) {
                    *f += a;
                }
            });
        });
    }
}

/// Changes what is known about the song `uri` (if it is still the one playing), then
/// looks at its vibe again, while it is new enough that a change will not jar.
fn update(uri: &str, f: impl FnOnce(&mut Song)) {
    let mut song = SONG.locked();
    let Some(s) = song.as_mut().filter(|s| s.uri == uri) else {
        return;
    };
    f(s);
    if s.began.elapsed().as_secs_f32() < 12.0 {
        let lately = LATELY.locked().clone();
        let others: Vec<usize> = lately
            .iter()
            .take(lately.len().saturating_sub(1))
            .copied()
            .collect();
        let best = choose(s, &others);
        if best != s.now {
            (s.was, s.now, s.turned) = (s.now, best, Instant::now());
            pair(s, &others);
            let mut lately = LATELY.locked();
            if let Some(last) = lately.last_mut() {
                *last = best;
            }
        }
    }
}

/// The song's map, worked out ahead: from then on its parts and loudness lead the
/// colours, a moment early, so they rise into a drop as it lands.
pub fn map(uri: &str, map: crate::details::SongMap) {
    update(uri, |s| s.map = Some(map));
}

/// What a companion panel is told of the map, once per song.
pub fn map_message() -> Option<serde_json::Value> {
    let song = SONG.locked();
    let s = song.as_ref()?;
    let m = s.map.as_ref()?;
    Some(serde_json::json!({
        "t": "m",
        "song": s.uri,
        "bpm": m.bpm,
        "beat0": m.beat0,
        "bars": 4,
        "sections": m.sections.iter().map(|(at, kind, energy)| serde_json::json!({"at": at, "kind": kind, "energy": energy})).collect::<Vec<_>>(),
        "drops": m.drops,
        "peaks": m.peaks,
        "bar_energy": m.bars,
    }))
}

pub fn cover(uri: &str, cover: Cover) {
    update(uri, |s| s.cover = Some(cover));
}

/// The tempo and key worked out for `uri`: "F# minor" and the like.
pub fn tempo(uri: &str, bpm: f32, key: &str) {
    update(uri, |s| s.tempo = Some((bpm, key.ends_with("minor"))));
}

/// The song's length and where it is, for its intro and outro.
pub fn clock(length_ms: u32, pos_ms: u32) {
    *CLOCK.locked() = (length_ms, pos_ms);
}

/// Each frame of sound while playing: `bars` from bass to treble, 0 to 1. Both the
/// window (while it draws a visualiser) and the feed (while the plugin listens) call
/// this; calls closer together than a frame are left out, so it keeps one pace.
pub fn hear(bars: &[f32]) {
    let mut song = SONG.locked();
    let Some(s) = song.as_mut() else { return };
    let dt = s.last.elapsed().as_secs_f32();
    if bars.is_empty() || dt < 0.025 {
        return;
    }
    s.last = Instant::now();
    let dt = dt.min(0.1);
    let loud = bars.iter().sum::<f32>() / bars.len() as f32;
    let bass = bars.iter().take(bars.len() / 6).sum::<f32>() / (bars.len() / 6).max(1) as f32;
    let ease = |v: &mut f32, to: f32, secs: f32| *v += (to - *v) * (dt / secs).min(1.0);
    ease(&mut s.quick, loud, 0.4);
    ease(&mut s.slow, loud, 3.0);
    if s.heard < 1.0 {
        s.mean = s.slow;
    }
    ease(&mut s.mean, loud, 40.0);
    ease(&mut s.bass_share, bass / (loud + 0.02), 2.0);
    s.heard += dt;
    s.loud = s.quick;
    // Lift: how far above (or below) its own usual the song is playing now.
    let rel = (s.slow - s.mean) / (s.mean + 0.05);
    let mut want = (0.45 + rel * 1.6).clamp(0.0, 1.0);
    let (length, pos) = *CLOCK.locked();
    // With the map, the bars a second and a half ahead lead, so the colours are on
    // their way up as a drop lands rather than after it.
    let ahead = s
        .map
        .as_ref()
        .and_then(|m| m.energy_at(pos as f32 / 1000.0 + 1.5));
    if let Some(e) = ahead {
        want = 0.65 * e + 0.35 * want;
    }
    let step = (want - s.lift).clamp(-dt * 0.35, dt * 0.35);
    s.lift += step;
    let before = s.section;
    // The section from the map when there is one; otherwise a rough guess from the
    // lift and the clock.
    if let Some(m) = &s.map {
        const KINDS: [&str; 8] = [
            "intro", "verse", "build", "chorus", "drop", "break", "bridge", "outro",
        ];
        if let Some(part) = m.section_at(pos as f32 / 1000.0) {
            s.section = KINDS
                .iter()
                .find(|k| **k == part.1)
                .copied()
                .unwrap_or("verse");
        }
    } else {
        if s.lift < 0.3 {
            s.low_lately = 6.0;
        } else {
            s.low_lately = (s.low_lately - dt).max(0.0);
        }
        let high = s.lift > 0.68;
        let low = s.lift < 0.36;
        s.section = if pos < 12_000 && !high {
            "intro"
        } else if length > 30_000 && pos + 15_000 > length {
            "outro"
        } else if high && !matches!(s.section, "chorus" | "drop") {
            if s.low_lately > 0.0 && s.bass_share > 1.15 {
                "drop"
            } else {
                "chorus"
            }
        } else if low {
            "verse"
        } else if s.section == "intro" || s.section == "outro" {
            "verse"
        } else {
            s.section
        };
    }
    // The partner's share: by the part of the song it is in, a long stretch of one
    // part swaying between the two every twenty seconds or so. Into a drop it moves
    // in under a second; otherwise over a couple.
    s.held = if s.section == before { s.held + dt } else { 0.0 };
    let part = s.section;
    let mut target: f32 = match part {
        "chorus" | "drop" => 1.0,
        "bridge" | "break" => 0.7,
        "build" => 0.45,
        _ => 0.0,
    };
    if s.held > 30.0 && ((s.held - 30.0) / 20.0) as u32 % 2 == 0 {
        target = if target > 0.5 { 0.35 } else { 0.6 };
    }
    let secs = if part == "drop" { 0.7 } else { 2.5 };
    s.shift += (target - s.shift) * (dt / secs).min(1.0);
    // Once the song's real energy has been heard, its vibe may change, once.
    if !s.rethought && s.heard > 20.0 {
        s.rethought = true;
        let lately = LATELY.locked().clone();
        let others: Vec<usize> = lately
            .iter()
            .take(lately.len().saturating_sub(1))
            .copied()
            .collect();
        let scores = scores(s, &others);
        let best = (0..VIBES.len())
            .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
            .unwrap_or(s.now);
        if best != s.now && scores[best] > scores[s.now] + 0.35 {
            (s.was, s.now, s.turned) = (s.now, best, Instant::now());
            pair(s, &others);
            drop(lately);
            if let Some(last) = LATELY.locked().last_mut() {
                *last = best;
            }
        }
    }
}

/// Where the colours are now: the four colours of the vibe (faded from the last one
/// for a few seconds after a change), the lift, and the loudness. `None` with no song.
pub fn now() -> Option<([Color32; 4], f32, f32)> {
    // A kept vibe stays put: its colours as they are, at a steady middle lift, with or
    // without a song.
    if let Some(v) = kept() {
        return Some((v.colors, 0.5, 0.5));
    }
    let song = SONG.locked();
    let s = song.as_ref()?;
    let k = (s.turned.elapsed().as_secs_f32() / 3.0).min(1.0);
    let k = k * k * (3.0 - 2.0 * k);
    let (a, b, c) = (&VIBES[s.was].colors, &VIBES[s.now].colors, &VIBES[s.alt].colors);
    let colors = std::array::from_fn(|i| a[i].lerp_to_gamma(b[i], k).lerp_to_gamma(c[i], s.shift));
    Some((colors, s.lift, s.loud))
}

/// Whether a change of vibe is still fading in, so the window keeps drawing.
pub fn fading() -> bool {
    kept().is_none()
        && SONG.lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| s.turned.elapsed().as_secs_f32() < 3.0)
}

/// What a companion panel is told: the vibe's name, its colours as the visualiser shows
/// them now (the one in front first), energy, mood, tempo, the section and the lift;
/// then the song's fine genres (`labels`) and how much each family of sound fits it.
pub fn message(pos_secs: f32) -> Option<serde_json::Value> {
    let (colors, lift, _) = now()?;
    let song = SONG.locked();
    let s = song.as_ref()?;
    let v = kept().unwrap_or(&VIBES[s.now]);
    Some(message_of(s, v, colors, lift, pos_secs))
}

fn message_of(s: &Song, v: &Vibe, colors: [Color32; 4], lift: f32, pos_secs: f32) -> serde_json::Value {
    let front = colors[1].lerp_to_gamma(colors[2], lift * 0.8);
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    let energy = if s.heard > 4.0 {
        (s.slow * 2.2).clamp(0.0, 1.0)
    } else {
        v.energy
    };
    let round = |x: f32| (x * 20.0).round() / 20.0;
    serde_json::json!({
        "t": "v",
        "song": s.uri,
        "name": v.name,
        "feel": v.feel,
        "colors": [rgb(front), rgb(colors[3]), rgb(colors[1]), rgb(colors[0])],
        "energy": round(energy),
        "valence": round(v.valence),
        "bpm": s.tempo.map(|t| (t.0 * 10.0).round() / 10.0),
        "section": s.section,
        "lift": round(lift),
        "pos": (pos_secs * 10.0).round() / 10.0,
        "genres": s.genres,
        // (By 0.05 in f64, so each is told as short as "0.35".)
        "family": family_shares(&s.family).map(|f| (f64::from(f) * 20.0).round() / 20.0),
    })
}

/// How much each family of sound fits, as shares of the whole (0 to 1, together 1;
/// all 0 while nothing is known), in the order of `dig::FAMILIES`, which is the feed's
/// contract: funk & soul, jazz, rock & psych, electronic, hip-hop, folk & roots, pop.
/// (The order is fixed rather than named in each message: seven names cost more bytes
/// every two seconds than they tell; a test holds it.)
fn family_shares(family: &[f32; 7]) -> [f32; 7] {
    let total: f32 = family.iter().map(|f| f.max(0.0)).sum();
    if !(total > 0.0) {
        return [0.0; 7];
    }
    family.map(|f| f.max(0.0) / total)
}

/// The longest vibe the feed can tell, with these genres and families (for the feed's
/// size, see `remote`'s tests).
#[cfg(test)]
pub(crate) fn longest_message(genres: &[&str], family: [f32; 7]) -> serde_json::Value {
    let mut s = fresh("spotify:track:4uLU6hMCjMI75M1A2tKUQC", family);
    (s.genres, s.tempo, s.section, s.heard, s.slow) = (labels(genres.iter().copied()), Some((127.3, true)), "chorus", 9.0, 0.17);
    let v = VIBES.iter().max_by_key(|v| v.name.len() + v.feel.len()).expect("vibes");
    message_of(&s, v, v.colors, 0.35, 123.4)
}

/// The most fine genres the feed tells of a song, and the longest each may be (chars).
pub const GENRES_MOST: usize = 8;
pub const GENRE_LONGEST: usize = 32;

/// Bumped each time the playing song's genres change once found, so the feed sends
/// its vibe at once rather than at its next turn (see `remote::write`).
static TOLD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times the playing song's genres were found and changed (see `TOLD`).
pub fn told() -> u64 {
    TOLD.load(std::sync::atomic::Ordering::Relaxed)
}

/// Gives the song `uri` these genres, if it is still the one playing: what was found
/// for a song since gone is dropped. True when they changed (and `TOLD` was bumped).
fn set_genres(uri: &str, list: Vec<String>) -> bool {
    let mut song = SONG.locked();
    let Some(s) = song.as_mut().filter(|s| s.uri == uri) else {
        return false;
    };
    if s.genres == list {
        return false;
    }
    s.genres = list;
    TOLD.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    true
}

/// Something was found or kept of a song's genres (see `genres::work`, `genres::heard`):
/// the playing song's are read again, from what is kept, and told when they changed.
/// What was looked up is never what labels the song: only its own, read now.
pub fn regenre() -> bool {
    // (A test's lookups are never the song's: the tests give `refresh` their own.)
    !cfg!(test) && refresh(genres_of)
}

/// (`regenre` with how the genres are read given, for the tests.) The song is read as
/// it plays now, and its genres given to it only if it still plays once they are read.
fn refresh(read: impl FnOnce(&crate::api::Track) -> Vec<String>) -> bool {
    let Some(track) = SONG.locked().as_ref().and_then(|s| s.track.clone()) else {
        return false;
    };
    set_genres(&track.uri, read(&track))
}

/// A song's fine genres, from what is kept here (nothing is asked): Discogs' styles
/// (`genres::of`), then the genre its own file's tags name (a local song), then
/// Discogs' broad genres. See `labels` for what is kept of them.
fn genres_of(track: &crate::api::Track) -> Vec<String> {
    let kept = crate::genres::of(track).unwrap_or_default();
    let tag = crate::local::is_local(&track.uri)
        .then(|| crate::local::entry(&track.uri))
        .flatten()
        .map(|e| e.genre)
        .unwrap_or_default();
    let tags = tag.split([';', ',', '\0', '|']).map(str::to_owned).collect::<Vec<_>>();
    labels(
        kept.styles
            .iter()
            .map(|(n, _)| n.as_str())
            .chain(tags.iter().map(String::as_str))
            .chain(kept.genres.iter().map(|(n, _)| n.as_str())),
    )
}

/// The names fit to tell, in their order: each tidied (`label`), the first of any
/// told twice (in any case) kept, `GENRES_MOST` at most.
pub fn labels<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names.into_iter().filter_map(label) {
        if out.len() == GENRES_MOST {
            break;
        }
        if !out.iter().any(|o| o.to_lowercase() == name.to_lowercase()) {
            out.push(name);
        }
    }
    out
}

/// One genre's name as told: spaces made single, an ID3 genre's number ("(17)") left
/// off, cut to `GENRE_LONGEST` characters. `None` for what is no genre's name: a
/// number, anything like a path, an address or a key, or nothing at all.
fn label(raw: &str) -> Option<String> {
    let mut text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    // ID3's "(17)Rock" and "(17)": the number of a genre in its old list.
    while let Some(rest) = text.strip_prefix('(').and_then(|r| r.split_once(')')).filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        text = rest.1.trim().to_owned();
    }
    let looks_like_a_path = text.starts_with(['/', '.', '~']) || text.contains("//") || text.chars().nth(1) == Some(':');
    let odd = |c: char| c.is_control() || matches!(c, '\\' | ':' | '@' | '=' | '<' | '>' | '{' | '}' | '[' | ']' | '"' | '`' | '$' | '%' | '#' | '?' | '*');
    let keyish = |w: &str| {
        let n = w.chars().count();
        n > 20 || (n >= 12 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(char::is_alphabetic))
    };
    if text.is_empty() || looks_like_a_path || text.chars().any(odd) || text.split(' ').any(keyish) || !text.chars().any(char::is_alphabetic) {
        return None;
    }
    let cut: String = text.chars().take(GENRE_LONGEST).collect();
    Some(cut.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that play a song of their own through `SONG`, one at a time.
    static PLAYING: Mutex<()> = Mutex::new(());

    fn playing(uri: &str, family: [f32; 7]) {
        let mut s = fresh(uri, family);
        s.track = Some(crate::api::Track { uri: uri.into(), ..Default::default() });
        *SONG.locked() = Some(s);
    }

    fn told_of(s: &Song) -> serde_json::Value {
        message_of(s, &VIBES[3], VIBES[3].colors, 0.5, 12.34)
    }

    /// The vibe as it was told before the genres and families were: kept here so the
    /// new fields are seen to be only added.
    fn old_message(s: &Song, v: &Vibe, colors: [Color32; 4], lift: f32, pos_secs: f32) -> serde_json::Value {
        let front = colors[1].lerp_to_gamma(colors[2], lift * 0.8);
        let rgb = |c: Color32| [c.r(), c.g(), c.b()];
        let energy = if s.heard > 4.0 { (s.slow * 2.2).clamp(0.0, 1.0) } else { v.energy };
        let round = |x: f32| (x * 20.0).round() / 20.0;
        serde_json::json!({
            "t": "v",
            "song": s.uri,
            "name": v.name,
            "feel": v.feel,
            "colors": [rgb(front), rgb(colors[3]), rgb(colors[1]), rgb(colors[0])],
            "energy": round(energy),
            "valence": round(v.valence),
            "bpm": s.tempo.map(|t| (t.0 * 10.0).round() / 10.0),
            "section": s.section,
            "lift": round(lift),
            "pos": (pos_secs * 10.0).round() / 10.0,
        })
    }

    #[test]
    fn the_vibe_tells_the_songs_genres_and_families() {
        let mut s = fresh("spotify:track:x", [0.0, 0.0, 2.0, 1.0, 0.0, 0.0, 1.0]);
        s.genres = labels(["Dubstep", "Drum n Bass", "Electronic"]);
        let m = told_of(&s);
        assert_eq!(m["genres"], serde_json::json!(["Dubstep", "Drum n Bass", "Electronic"]));
        assert_eq!(m["family"], serde_json::json!([0.0, 0.0, 0.5, 0.25, 0.0, 0.0, 0.25]));
        // Nothing known: no genres, and no family more than another.
        let m = told_of(&fresh("spotify:track:y", [0.0; 7]));
        assert_eq!(m["genres"], serde_json::json!([]));
        assert_eq!(m["family"], serde_json::json!(vec![0.0; 7]));
        // Shares by 0.05, together about 1.
        let m = told_of(&fresh("spotify:track:z", [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]));
        assert_eq!(m["family"], serde_json::json!([0.35, 0.35, 0.35, 0.0, 0.0, 0.0, 0.0]));
    }

    /// The order of "family" is the feed's contract: whatever reads it counts on it.
    #[test]
    fn the_families_are_told_in_their_fixed_order() {
        assert_eq!(crate::dig::FAMILIES, ["Funk & soul", "Jazz", "Rock & psych", "Electronic", "Hip-hop", "Folk & roots", "Pop"]);
        let shares = |words: &str| told_of(&fresh("spotify:track:x", crate::dig::families_in(words)))["family"].clone();
        let top = |words: &str| {
            let f = shares(words);
            (0..7).max_by(|a, b| f[*a].as_f64().unwrap().total_cmp(&f[*b].as_f64().unwrap())).unwrap()
        };
        assert_eq!(top("dubstep"), 3);
        assert_eq!(top("metal"), 2);
        assert_eq!(top("bebop"), 1);
        let feed = include_str!("remote.rs");
        assert!(feed.contains("fixed order funk & soul, jazz, rock & psych, electronic,") && feed.contains("hip-hop, folk & roots, pop"), "the feed's notes say the order");
    }

    #[test]
    fn genres_are_kept_in_order_once_each_eight_at_most_and_short() {
        assert_eq!(labels(["Deep House", "deep  house", "House", "DEEP HOUSE", "Techno"]), ["Deep House", "House", "Techno"]);
        let many: Vec<String> = (0..12).map(|i| format!("Style {}", (b'A' + i) as char)).collect();
        let kept = labels(many.iter().map(String::as_str));
        assert_eq!(kept.len(), GENRES_MOST);
        assert_eq!(kept[0], "Style A");
        assert_eq!(kept[7], "Style H");
        let long = labels(["Progressive Melodic Ambient Psychedelic Space Rock Forever"]);
        assert_eq!(long, ["Progressive Melodic Ambient Psyc"]);
        assert_eq!(long[0].chars().count(), GENRE_LONGEST);
        let accents = labels(["Música Popular Brasileira Contemporânea Tropicália"]);
        assert!(accents[0].chars().count() <= GENRE_LONGEST);
        // ID3's genre numbers, and what is no genre at all.
        assert_eq!(labels(["(17)Rock", "(17)", "17", "  ", "", "Funk / Soul"]), ["Rock", "Funk / Soul"]);
        let never = [
            "/home/someone/Music/song.mp3",
            "C:\\Users\\someone\\song.mp3",
            "~/music",
            "https://example.com/x",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "sk-ant-api03-AbCdEf123456",
            "token=abc",
            "a@b",
            "eyJhbGciOiJIUzI1NiJ9",
            "Rock\u{7}",
        ];
        for bad in never {
            assert!(labels([bad]).is_empty(), "{bad}");
        }
    }

    #[test]
    fn found_genres_are_told_at_once_and_only_to_their_own_song() {
        let _one = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        playing("spotify:track:now", [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let before = told();
        assert!(refresh(|t| {
            assert_eq!(t.uri, "spotify:track:now");
            labels(["Dubstep"])
        }));
        assert_eq!(told(), before + 1, "told once");
        let m = message(3.0).expect("a song plays");
        assert_eq!(m["genres"], serde_json::json!(["Dubstep"]));
        // The same found again: nothing more to tell.
        assert!(!refresh(|_| labels(["Dubstep"])));
        assert_eq!(told(), before + 1);
        // A lookup that ends after its song has gone labels nothing.
        assert!(!refresh(|_| {
            playing("spotify:track:next", [0.0; 7]);
            labels(["Death Metal"])
        }));
        assert_eq!(told(), before + 1);
        assert_eq!(message(1.0).expect("a song plays")["genres"], serde_json::json!([]));
        // Nor does one given for another song.
        assert!(!set_genres("spotify:track:now", labels(["Polka"])));
        assert_eq!(message(1.0).expect("a song plays")["genres"], serde_json::json!([]));
        assert!(set_genres("spotify:track:next", labels(["Grime"])));
        assert_eq!(message(1.0).expect("a song plays")["genres"], serde_json::json!(["Grime"]));
        *SONG.locked() = None;
    }

    /// A theme picked while a song plays asks for its cover again, and tells of the song again:
    /// what is known of it, and so its colours, stay as they are.
    #[test]
    fn a_song_told_of_again_keeps_its_vibe() {
        let _one = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        playing("spotify:track:same", [0.0; 7]);
        set_genres("spotify:track:same", labels(["Grime"]));
        let now = SONG.locked().as_mut().map(|s| {
            s.now = (s.now + 3) % VIBES.len();
            s.now
        });
        song(&crate::api::Track { uri: "spotify:track:same".into(), ..Default::default() });
        assert_eq!(SONG.locked().as_ref().map(|s| s.now), now);
        assert_eq!(message(1.0).expect("a song plays")["genres"], serde_json::json!(["Grime"]));
        *SONG.locked() = None;
    }

    /// The new fields are only added: without them, the vibe is told as it was.
    #[test]
    fn without_genres_and_family_the_vibe_is_told_as_before() {
        let mut s = fresh("spotify:track:x", [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.genres = labels(["Hard Bop"]);
        s.tempo = Some((123.456, true));
        s.section = "chorus";
        for (heard, slow) in [(0.0, 0.0), (9.0, 0.21)] {
            (s.heard, s.slow) = (heard, slow);
            for (i, v) in VIBES.iter().enumerate().step_by(5) {
                let colors = VIBES[(i + 1) % VIBES.len()].colors;
                let mut m = message_of(&s, v, colors, 0.37, 61.27);
                let obj = m.as_object_mut().unwrap();
                assert!(obj.remove("genres").is_some() && obj.remove("family").is_some());
                assert_eq!(m.to_string(), old_message(&s, v, colors, 0.37, 61.27).to_string());
            }
        }
    }

    /// One vibe as the feed tells it, for the notes (`--nocapture`).
    #[test]
    fn a_vibe_as_told() {
        let mut s = fresh("spotify:track:4uLU6hMCjMI75M1A2tKUQC", crate::dig::families_in("dubstep"));
        for (f, a) in s.family.iter_mut().zip([0.0, 0.0, 0.4, 1.2, 0.3, 0.0, 0.1]) {
            *f += a;
        }
        s.genres = labels(["Dubstep", "Bass Music", "Electronic"]);
        s.tempo = Some((140.0, true));
        s.section = "drop";
        println!("{}", message_of(&s, &VIBES[5], VIBES[5].colors, 0.8, 74.2));
    }

    fn pixels(rgb: [u8; 3]) -> Vec<u8> {
        rgb.iter().copied().cycle().take(3 * 400).collect()
    }

    #[test]
    fn browns_and_greys_are_no_colour_and_blue_is_blue() {
        for dull in [
            [150, 100, 60],
            [200, 170, 140],
            [120, 120, 120],
            [90, 60, 40],
        ] {
            let c = read_cover(&pixels(dull));
            assert!(c.hues.iter().all(|h| *h == 0.0), "{dull:?} voted for a hue");
        }
        let blue = read_cover(&pixels([40, 110, 230]));
        let top = (0..36)
            .max_by(|a, b| blue.hues[*a].total_cmp(&blue.hues[*b]))
            .unwrap();
        assert!((20..23).contains(&top), "blue read as bin {top}");
    }

    /// Two hundred songs with covers of no real colour: the vibes spread wide, and the
    /// warm ones (ember, sunrise) are not what most songs get.
    #[test]
    fn songs_spread_across_the_vibes() {
        let mut count = [0usize; VIBES.len()];
        let mut lately: Vec<usize> = Vec::new();
        for n in 0..200 {
            let mut s = fresh(&format!("spotify:track:{n:x}song"), [0.0; 7]);
            s.cover = Some(read_cover(&pixels([160, 120, 80])));
            s.tempo = Some((70.0 + (n * 37 % 100) as f32, n % 3 == 0));
            let pick = choose(&s, &lately);
            count[pick] += 1;
            lately.push(pick);
            let extra = lately.len().saturating_sub(6);
            lately.drain(..extra);
        }
        let warm: usize = ["ember", "gold", "sunset", "citrus"].iter().map(|w| count[VIBES.iter().position(|v| v.name == *w).unwrap()]).sum();
        assert!(warm < 40, "warm vibes {warm} of 200: {count:?}");
        assert!(
            count.iter().filter(|c| **c > 0).count() >= 12,
            "only a few vibes used: {count:?}"
        );
        assert!(
            count.iter().all(|c| *c < 40),
            "one vibe took over: {count:?}"
        );
    }

    /// The vibes go round the whole colour wheel, and none of them ends in white: the
    /// bright end and the flare keep their colour (the muted two aside).
    #[test]
    fn the_vibes_cover_the_rainbow_in_colour() {
        let mut wheel = [false; 12];
        for v in &VIBES {
            let (hue, _) = hue_of(v.colors[1]);
            wheel[(hue / 30.0) as usize % 12] |= !v.muted;
            if !v.muted {
                for c in &v.colors[1..] {
                    assert!(hue_of(*c).1 >= 0.3, "{} has a whitish colour {c:?}", v.name);
                }
            }
        }
        assert!(wheel.iter().filter(|w| **w).count() >= 10, "{wheel:?}");
    }

    /// Every vibe has a partner to move into for a chorus: another colour, a little
    /// round the wheel.
    #[test]
    fn every_vibe_has_a_partner_round_the_wheel() {
        for now in 0..VIBES.len() {
            let mut s = fresh("song", [0.0; 7]);
            s.now = now;
            pair(&mut s, &[]);
            let (a, b) = (hue_of(VIBES[now].colors[1]).0, hue_of(VIBES[s.alt].colors[1]).0);
            let d = (a - b).abs() % 360.0;
            assert!(s.alt != now && (VIBES[now].muted || (35.0..=160.0).contains(&d.min(360.0 - d))), "{} with {}", VIBES[now].name, VIBES[s.alt].name);
        }
    }

    #[test]
    fn a_blue_cover_leans_to_blue_vibes() {
        let blues = ["glacier", "abyss", "tide", "smoke", "electric", "midnight", "storm", "mint"];
        let mut hits = 0;
        for n in 0..40 {
            let mut s = fresh(&format!("song{n}"), [0.0; 7]);
            s.cover = Some(read_cover(&pixels([40, 110, 230])));
            hits += blues.contains(&VIBES[choose(&s, &[])].name) as usize;
        }
        assert!(hits >= 28, "{hits} of 40 blue");
    }
}
