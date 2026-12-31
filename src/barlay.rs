//! How the player bar lays itself out for how wide it is: which of its parts are shown
//! (`fluid::BAR`, the one order they give way in), how wide the song's title and the
//! volume slider are, and where the transport controls stand. Numbers only, so every
//! width can be tried in a test.
//!
//! On a wide bar the seek bar sits between the song and the buttons, under the
//! transport controls. Under `BESIDE_FROM` it takes the bar's whole width on a line of
//! its own, and the rest moves up into a shorter row over it: once, at that width,
//! whatever is playing.

use crate::fluid::{BAR, Bar, Row, Shown};

/// The narrowest bar with the seek bar between its two sides.
pub const BESIDE_FROM: f32 = 1160.0;
/// The least the seek bar is there.
const SEEK_LEAST: f32 = 240.0;
/// What the transport controls keep either side of their middle, with the air beside
/// them: with shuffle and repeat, and without.
const MODES: f32 = 121.0;
const PLAIN: f32 = 76.0;
/// The least a title is cut to while its buttons are still there.
const TITLE_LEAST: f32 = 96.0;
const VOLUME: f32 = 84.0;
const VOLUME_LEAST: f32 = 36.0;
/// A button of the song's, after its title.
const BUTTON: f32 = 32.0;

/// What the bar's parts take, as measured in the font in use. `[with words, without]`.
pub struct Sizes {
    pub queue: [f32; 2],
    pub lyrics: [f32; 2],
    pub party: f32,
    /// In a party: its reactions.
    pub react: bool,
    /// 0 with nothing to say.
    pub note: [f32; 2],
    /// The time at one end of the seek bar, with its gaps.
    pub times: f32,
}

pub struct Lay {
    pub row: Row<Bar>,
    /// The seek bar is between the two sides.
    pub beside: bool,
    /// The song's block and the title in it.
    pub left: f32,
    pub title: f32,
    /// What is empty between the song's block and the transport: the song never takes it
    /// (see `lay`), but why it couldn't be played may, as that is there only then.
    pub spare: f32,
    /// The buttons' block.
    pub right: f32,
    /// 0 when it is not there.
    pub volume: f32,
    /// Where the play button's middle is, from the bar's left edge.
    pub middle: f32,
}

/// The buttons, with the volume slider `volume` wide.
fn right(row: &Row<Bar>, z: &Sizes, volume: f32) -> f32 {
    let words = usize::from(!row.full(Bar::Labels));
    let part = |what: Bar, w: f32| if row.has(what) { w } else { 0.0 };
    let note = z.note[usize::from(!row.full(Bar::Note))];
    part(Bar::Queue, z.queue[words] + 6.0)
        + part(Bar::Party, z.party + 6.0)
        + if z.react { part(Bar::React, 28.0 + 6.0) } else { 0.0 }
        // (The overlay's button, or the bar's ⋯ in its place.)
        + BUTTON + 4.0 + 6.0
        + if note > 0.0 { part(Bar::Note, note + 4.0 + 6.0) } else { 0.0 }
        + part(Bar::Audio, 28.0 + 6.0)
        + part(Bar::Volume, volume + 6.0)
        + part(Bar::Mute, BUTTON + 6.0)
        + part(Bar::Lyrics, 6.0 + z.lyrics[words] + 6.0)
}

/// The song's block without its title.
fn beside_title(row: &Row<Bar>, beside: bool) -> f32 {
    let buttons = [Bar::Download, Bar::Heart, Bar::Song].iter().filter(|b| row.has(**b)).count() as f32 * BUTTON;
    (if beside { 58.0 } else { 40.0 }) + 18.0 + buttons
}

fn volume_least(row: &Row<Bar>) -> f32 {
    match row.shown(Bar::Volume) {
        Shown::Full => VOLUME,
        Shown::Menu => 0.0,
        _ => VOLUME_LEAST,
    }
}

/// Either side of the play button's middle, what is the transport's (and, on a wide
/// bar, the seek bar's at its least).
fn middle(row: &Row<Bar>, z: &Sizes, beside: bool) -> f32 {
    if beside { SEEK_LEAST / 2.0 + z.times + 8.0 } else if row.has(Bar::Modes) { MODES } else { PLAIN }
}

/// The narrowest bar everything left in `row` fits in.
fn need(row: &Row<Bar>, z: &Sizes, beside: bool) -> f32 {
    let (l, r, mid) = (beside_title(row, beside) + TITLE_LEAST, right(row, z, volume_least(row)), middle(row, z, beside));
    // (The transport controls in the bar's middle, so each half needs what the fuller
    // does; on the narrowest they move right of it for the song.)
    if row.has(Bar::Modes) { 2.0 * (mid + l.max(r)) } else { 2.0 * mid + r + l.max(r) }
}

/// Where the play button's middle is, from the left: the bar's, or as far right of it
/// as the song needs and the buttons spare.
fn stands(w: f32, row: &Row<Bar>, z: &Sizes, beside: bool) -> f32 {
    if row.has(Bar::Modes) {
        return w / 2.0;
    }
    (w / 2.0).max((beside_title(row, beside) + TITLE_LEAST + PLAIN).min(w - right(row, z, volume_least(row)) - PLAIN))
}

/// The title's room on a bar `w` wide with `row`'s steps taken, the play button `stands`
/// from its left.
fn title(w: f32, stands: f32, row: &Row<Bar>, z: &Sizes, beside: bool) -> f32 {
    // (Wide, the song's block takes what the seek bar can spare past its longest.)
    let most = if beside { (w / 2.0 - 375.0).clamp(368.0, 640.0) } else { 326.0 };
    (stands - middle(row, z, beside)).min(most) - beside_title(row, beside)
}

/// The title's room of the `name` there is, for words `wide`: past a usual title's only
/// as much as they need, so the buttons after a short one stay near it.
pub fn title_room(name: f32, wide: f32) -> f32 {
    name.min(wide.ceil().max(248.0))
}

pub fn lay(w: f32, z: &Sizes) -> Lay {
    let beside = w >= BESIDE_FROM;
    // (On a line of its own the seek bar gives the two sides room back: what had gone by
    // then stays gone.)
    let wide = (!beside).then(|| lay(BESIDE_FROM, z));
    let taken = Row::settle(BAR, w, |row| need(row, z, beside)).taken();
    let row = Row::after(BAR, taken.max(wide.as_ref().map_or(0, |l| l.row.taken())));
    // Nor does the title grow back as a button beside it goes, nor the transport's side
    // of the bar: no wider than they were at the width each step before was taken at.
    let rest = |w: f32, row: &Row<Bar>| w - stands(w, row, z, beside);
    let (mut after, mut name) = (rest(w, &row), f32::INFINITY);
    for taken in 0..row.taken() {
        let before = Row::after(BAR, taken);
        let from = need(&before, z, beside);
        if from >= w && (beside || from < BESIDE_FROM) {
            after = after.min(rest(from, &before));
            name = name.min(title(from, from - rest(from, &before), &before, z, beside));
        }
    }
    let stands = w - after;
    let name = name.min(title(w, stands, &row, z, beside)).max(24.0);
    let volume = match row.shown(Bar::Volume) {
        Shown::Tight if row.giving(Bar::Volume) => {
            let room = w - stands - middle(&row, z, beside);
            (VOLUME_LEAST + room - right(&row, z, VOLUME_LEAST)).clamp(VOLUME_LEAST, VOLUME)
        }
        _ => volume_least(&row),
    }
    .min(wide.map_or(VOLUME, |l| l.volume));
    let right = right(&row, z, volume);
    let left = beside_title(&row, beside) + name;
    Lay { beside, left, title: name, spare: (stands - middle(&row, z, beside) - left).max(0.0), right, volume, middle: stands, row }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars as they come: plain, in a party, YouTube limited, offline in wide words, an
    /// hour-long song, and a font half as wide again.
    fn bars() -> Vec<Sizes> {
        let plain = || Sizes { queue: [82.0, 28.0], lyrics: [80.0, 28.0], party: 28.0, react: false, note: [0.0, 0.0], times: 52.0 };
        vec![
            plain(),
            Sizes { party: 46.0, react: true, ..plain() },
            Sizes { note: [126.0, 8.0], ..plain() },
            Sizes { party: 46.0, react: true, note: [140.0, 8.0], times: 80.0, ..plain() },
            Sizes { queue: [123.0, 28.0], lyrics: [120.0, 28.0], party: 69.0, react: true, note: [210.0, 12.0], times: 100.0 },
        ]
    }

    #[test]
    fn nothing_in_the_bar_comes_back_or_overlaps_at_any_width() {
        for (n, z) in bars().iter().enumerate() {
            let mut was: Option<Lay> = None;
            for half in (636..=5200).rev() {
                let w = half as f32 / 2.0;
                let l = lay(w, z);
                let mid = middle(&l.row, z, l.beside);
                assert!(l.left <= l.middle - mid + 0.01, "bar {n} at {w}: the song ({}) runs under the transport ({})", l.left, l.middle - mid);
                assert!(l.spare >= 0.0 && l.left + l.spare <= (l.middle - mid).max(l.left) + 0.01, "bar {n} at {w}: an error ({} more) runs under the transport", l.spare);
                assert!(l.right <= w - l.middle - mid + 0.01, "bar {n} at {w}: the buttons ({}) run under the transport", l.right);
                if let Some(was) = &was {
                    assert!(l.row.taken() >= was.row.taken(), "bar {n} at {w}: a step was taken back");
                    assert!(l.title <= was.title + 0.01, "bar {n} at {w}: the title grew from {} to {}", was.title, l.title);
                    assert!(l.volume <= was.volume + 0.01, "bar {n} at {w}: the slider grew from {} to {}", was.volume, l.volume);
                    assert!(was.beside || !l.beside);
                    // (Either side of the play button only ever gets narrower.)
                    assert!(l.middle <= was.middle + 0.01 && w - l.middle <= w + 0.5 - was.middle + 0.01, "bar {n} at {w}: the transport went from {} to {}", was.middle, l.middle);
                }
                was = Some(l);
            }
        }
    }

    #[test]
    fn a_long_title_has_the_room_of_a_very_wide_bar() {
        let l = lay(2540.0, &bars()[0]);
        assert!(l.title >= 400.0, "{}", l.title);
        // The seek bar (longest 640) and its times are still clear of it.
        assert!(l.left <= l.middle - 320.0 - 52.0, "{} beside {}", l.left, l.middle);
    }

    #[test]
    fn a_short_title_keeps_its_buttons_near() {
        assert_eq!(title_room(460.0, 70.0), 248.0);
        assert_eq!(title_room(460.0, 300.2), 301.0);
        assert_eq!(title_room(460.0, 900.0), 460.0);
        assert_eq!(title_room(120.0, 900.0), 120.0);
    }

    #[test]
    fn a_plain_bar_keeps_everything_on_a_usual_window_and_a_title_on_the_narrowest() {
        let z = &bars()[0];
        // 1280 wide, less the gaps and the tile's frame.
        assert_eq!(lay(1238.0, z).row.taken(), 0);
        let least = lay(318.0, z);
        assert!(least.title >= 64.0, "{}", least.title);
        assert!(!least.row.has(Bar::Modes));
    }
}
