//! One layout language for the bars and a list's header: how each gives way as the
//! window gets narrower, and in which order.
//!
//! A row is a list of things that each take some room. Short of room, it gives way one
//! step at a time along an order written down once (`BAR`, `TOP`, `HEAD`): a thing is
//! full, then tight (its words go, its picture stays), then short, then in the row's
//! menu. `Row::settle` takes as many steps of the order as the room asks for and no
//! more, so a narrower row has always taken the same steps as a wider one and perhaps
//! some after: nothing that went comes back while the window is still getting narrower.
//!
//! What a row is measured by matters as much. Its room must not grow while the window
//! shrinks, and it does when a panel beside the page goes away. `Panes` says when the
//! side panels go, always leaving the page `PAGE` at least, and `steady` is the room a
//! page's header goes by: the least a page has had at any wider window.

use eframe::egui;

/// How much of a thing is shown. Later is less, and a narrower window only ever goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shown {
    /// With its words.
    Full,
    /// Its picture alone, or at its least width.
    Tight,
    /// Less than that: one line where there were two, a smaller picture.
    Short,
    /// Not in the row: in its menu.
    Menu,
}

/// One step of a row's order: this thing is now shown so.
pub type Step<T> = (T, Shown);

/// What a row has settled on: how many steps of its order it has taken.
pub struct Row<T: 'static> {
    order: &'static [Step<T>],
    taken: usize,
}

impl<T: Copy + PartialEq> Row<T> {
    /// The fewest steps of `order` after which what is left fits: `need` is what the
    /// row takes as `Row` says, asked after each step. (Out of steps, all are taken.)
    pub fn settle(order: &'static [Step<T>], room: f32, need: impl Fn(&Row<T>) -> f32) -> Row<T> {
        let mut row = Row { order, taken: 0 };
        while row.taken < order.len() && need(&row) > room {
            row.taken += 1;
        }
        row
    }

    /// How `what` is shown: as the last step taken about it says.
    pub fn shown(&self, what: T) -> Shown {
        self.order[..self.taken].iter().rev().find(|(t, _)| *t == what).map_or(Shown::Full, |(_, shown)| *shown)
    }

    /// `what` is in the row at all.
    pub fn has(&self, what: T) -> bool {
        self.shown(what) != Shown::Menu
    }

    /// `what` still has its words.
    pub fn full(&self, what: T) -> bool {
        self.shown(what) == Shown::Full
    }

    /// The last step taken was about `what`: it may take what room that step left over.
    /// After the next one it is held at its least, or that one's room would give it back.
    pub fn giving(&self, what: T) -> bool {
        self.taken > 0 && self.order[self.taken - 1].0 == what
    }

    /// The row with its first `taken` steps taken.
    pub fn after(order: &'static [Step<T>], taken: usize) -> Row<T> {
        Row { order, taken: taken.min(order.len()) }
    }

    pub fn taken(&self) -> usize {
        self.taken
    }
}

/// The least a page keeps beside the side panels, its frame and the gaps included: at
/// this a song list still has its Album column and a list's header all its buttons.
pub const PAGE: f32 = 734.0;
/// The library folded to its covers (see `views::RAIL_W`), and the least it and the
/// queue are open.
pub const RAIL: f32 = 80.0;
pub const LIBRARY: f32 = 280.0;
pub const QUEUE: f32 = 240.0;

/// The queue's panel folded to its covers: the library's rail, on the other side.
pub const SIDE_RAIL: f32 = RAIL;
/// The narrowest either side panel is left open, where the window has the room: the
/// queue's tabs and its two buttons side by side. Only while it is dragged is it narrower
/// (see `split`).
pub const SIDE_LEAST: f32 = 252.0;
/// How wide each opens at first, where the window has the room.
pub const SIDE_USUAL: f32 = 290.0;
pub const LIBRARY_USUAL: f32 = LIBRARY;
/// The widest the panel is while it says how to start a party: a name, a button and a few
/// short rows, which only leave the rest of a wider one empty. (The queue, with its long
/// titles, may be wider, in a party as out of one.)
pub const PARTY_MOST: f32 = 340.0;

/// The panel on the right (the queue, or the party): put away, a rail of covers, or
/// open. One of the three, always; its edge dragged goes between the last two, and only
/// its ×, its button and its key put it away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Hidden,
    Minimized,
    Expanded,
}

/// The side panels a window has room for beside a page.
pub struct Panes;

impl Panes {
    /// The narrowest window with the queue open beside the page: it folds to its rail first.
    pub const QUEUE_FROM: f32 = PAGE + LIBRARY + QUEUE;
    /// Then the library folds to its covers: beside the queue's rail, and with nothing on the
    /// other side.
    pub const BOTH_FROM: f32 = PAGE + LIBRARY + SIDE_RAIL;
    pub const LIBRARY_FROM: f32 = PAGE + LIBRARY;
    /// Then the queue's rail goes: it opens over the page.
    pub const SIDE_RAIL_FROM: f32 = 760.0;
    /// Then the library's too.
    pub const RAIL_FROM: f32 = 600.0;

    /// The widest the library (or the queue) may be dragged, with `beside` taken by the
    /// other: never into the page's own least.
    pub fn widest(window: f32, least: f32, beside: f32) -> f32 {
        (window * 0.3).min(window - PAGE - beside).max(least)
    }
}

/// The room a page goes by for what it shows: `page`, its width as it is, or the least
/// a page has at any window wider than this one, when that is less. A panel going
/// away gives the page room; its header does not unfold again for it.
pub fn steady(window: f32, page: f32) -> f32 {
    let at = |from: f32, least: f32| if window < from { least } else { f32::INFINITY };
    page.min(at(Panes::QUEUE_FROM, PAGE)).min(at(Panes::SIDE_RAIL_FROM, Panes::SIDE_RAIL_FROM - RAIL - SIDE_RAIL)).min(at(Panes::RAIL_FROM, Panes::RAIL_FROM - RAIL))
}

/// `least` at `from` and under, `most` at `to` and over, evenly between: a size that
/// follows the window instead of stepping.
pub fn between(room: f32, (from, least): (f32, f32), (to, most): (f32, f32)) -> f32 {
    least + (most - least) * ((room - from) / (to - from)).clamp(0.0, 1.0)
}

/// The player bar's right-hand group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bar {
    /// YouTube's limit, or being offline, said beside the volume.
    Note,
    /// The Queue and Lyrics buttons.
    Labels,
    Volume,
    Mute,
    Mini,
    Audio,
    React,
    Party,
    Lyrics,
    Queue,
    /// Shuffle and repeat, either side of the three transport controls.
    Modes,
    /// The song's own buttons, after its title: as a file, its heart, its ⋯ (which a
    /// right-click on it opens as well).
    Download,
    Heart,
    Song,
}

/// What goes first in the player bar, into its ⋯ (which takes the overlay button's
/// button's place). The song, the three transport controls and the seek bar never go.
pub const BAR: &[Step<Bar>] = &[
    (Bar::Note, Shown::Tight),
    (Bar::Labels, Shown::Tight),
    (Bar::Volume, Shown::Tight),
    (Bar::Mini, Shown::Menu),
    (Bar::Volume, Shown::Menu),
    (Bar::Download, Shown::Menu),
    (Bar::Audio, Shown::Menu),
    (Bar::Heart, Shown::Menu),
    (Bar::Mute, Shown::Menu),
    (Bar::React, Shown::Menu),
    (Bar::Note, Shown::Menu),
    (Bar::Modes, Shown::Menu),
    (Bar::Party, Shown::Menu),
    (Bar::Song, Shown::Menu),
    (Bar::Lyrics, Shown::Menu),
    (Bar::Queue, Shown::Menu),
];

/// The top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Top {
    Logo,
    /// The name beside the logo.
    Name,
    /// Home's and Dig's words; short, their icons closer together.
    Places,
    /// The listener's name beside their mark.
    Account,
    /// Back and forward: tight, back alone.
    Arrows,
    Theme,
    Pin,
    /// Tight and short it follows the room, down to its least; in the menu it is its
    /// glass alone.
    Search,
    /// An update to install.
    Notice,
    /// The wheel that turns while a page loads.
    Busy,
    Maximize,
}

/// What goes first in the top bar. The library's button, back, Home and Dig, a way to
/// search, the account and closing the window never go.
pub const TOP: &[Step<Top>] = &[
    (Top::Search, Shown::Tight),
    (Top::Notice, Shown::Tight),
    (Top::Places, Shown::Tight),
    (Top::Name, Shown::Menu),
    (Top::Account, Shown::Tight),
    (Top::Notice, Shown::Short),
    (Top::Search, Shown::Short),
    (Top::Theme, Shown::Menu),
    (Top::Pin, Shown::Menu),
    (Top::Arrows, Shown::Tight),
    (Top::Maximize, Shown::Menu),
    (Top::Logo, Shown::Menu),
    (Top::Search, Shown::Menu),
    (Top::Busy, Shown::Menu),
    (Top::Places, Shown::Short),
];

/// The search box at each of its sizes: its most by the bar's width, and its leasts.
pub fn search_most(bar: f32) -> f32 {
    (bar * 0.4).clamp(180.0, 560.0)
}
pub const SEARCH_TIGHT: f32 = 204.0;
/// (Its glass, the word Search and its clear button.)
pub const SEARCH_SHORT: f32 = 132.0;

/// The buttons under a page's title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Head {
    Export,
    Share,
    Download,
    AddTo,
    Mix,
    Radio,
    Shuffle,
}

/// What goes first under a page's title: into the page's ⋯. Play, Follow and the ⋯
/// itself never go.
pub const HEAD: &[Step<Head>] = &[
    (Head::Export, Shown::Tight),
    (Head::Download, Shown::Tight),
    (Head::Export, Shown::Menu),
    (Head::AddTo, Shown::Menu),
    (Head::Radio, Shown::Menu),
    (Head::Share, Shown::Menu),
    (Head::Mix, Shown::Menu),
    (Head::Download, Shown::Menu),
    (Head::Shuffle, Shown::Menu),
];

/// What a page says about its list: the filter box, the sort, the count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Length,
    Filter,
    Sort,
    Refresh,
    Count,
}

pub const TOOLS: &[Step<Tool>] = &[
    (Tool::Length, Shown::Menu),
    (Tool::Filter, Shown::Tight),
    (Tool::Sort, Shown::Tight),
    (Tool::Count, Shown::Menu),
    (Tool::Refresh, Shown::Menu),
    (Tool::Filter, Shown::Short),
];

/// Where a thing of a row was drawn, and how, for the test that sweeps the window's
/// sizes (`sweep`). Nothing outside tests.
#[cfg(test)]
pub fn note(ui: &egui::Ui, name: &'static str, shown: Shown, rect: egui::Rect) {
    let ctx = ui.ctx();
    let pass = ctx.cumulative_pass_nr();
    let clip = ui.clip_rect();
    ctx.data_mut(|d| {
        let all: &mut Noted = d.get_temp_mut_or_default(egui::Id::unique("fluid-notes"));
        if all.0 != pass {
            *all = (pass, Vec::new());
        }
        all.1.push((name, shown, rect, clip));
    });
}

#[cfg(test)]
pub type Noted = (u64, Vec<(&'static str, Shown, egui::Rect, egui::Rect)>);

#[cfg(not(test))]
#[inline(always)]
pub fn note(_: &egui::Ui, _: &'static str, _: Shown, _: egui::Rect) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every order only ever goes on: no step shows a thing more than one before it.
    #[test]
    fn no_order_ever_brings_a_thing_back() {
        fn goes_on<T: Copy + PartialEq + std::fmt::Debug>(order: &[Step<T>]) {
            for (i, (what, shown)) in order.iter().enumerate() {
                for (before, was) in &order[..i] {
                    assert!(before != what || was < shown, "{what:?} is {shown:?} after it was {was:?}");
                }
            }
        }
        goes_on(BAR);
        goes_on(TOP);
        goes_on(HEAD);
        goes_on(TOOLS);
    }

    #[test]
    fn a_narrower_row_has_taken_every_step_of_a_wider_one() {
        // Whatever each thing takes, and even if a step were to cost room.
        let widths = |row: &Row<Bar>| 40.0 + [Bar::Note, Bar::Labels, Bar::Volume, Bar::Audio].iter().map(|w| match row.shown(*w) { Shown::Full => 90.0, Shown::Tight => 36.0, _ => 0.0 }).sum::<f32>();
        let mut was = 0;
        for room in (0..=500).rev() {
            let row = Row::settle(BAR, room as f32, widths);
            assert!(row.taken() >= was, "{room}: a step was taken back");
            assert!(widths(&row) <= room as f32 || row.taken() == BAR.len(), "{room}");
            was = row.taken();
        }
        assert_eq!(was, BAR.len());
        assert_eq!(Row::settle(BAR, 400.0, widths).taken(), 0);
    }

    /// The page's own width jumps as a panel goes; the room its header goes by never
    /// grows while the window gets narrower.
    #[test]
    fn the_room_a_header_goes_by_never_grows_as_the_window_narrows() {
        for beside in [true, false] {
            let page = |w: f32| {
                let library = if w >= if beside { Panes::BOTH_FROM } else { Panes::LIBRARY_FROM } { LIBRARY } else if w >= Panes::RAIL_FROM { RAIL } else { 0.0 };
                w - library - if !beside || w < Panes::SIDE_RAIL_FROM { 0.0 } else if w >= Panes::QUEUE_FROM { QUEUE } else { SIDE_RAIL }
            };
            let (mut was, mut jumped) = (f32::INFINITY, 0);
            for tenth in (3600..=25600).rev() {
                let w = tenth as f32 / 10.0;
                let room = steady(w, page(w));
                assert!(room <= was + 1e-3, "{w}: {was} then {room}");
                assert!(room <= page(w) + 1e-3);
                jumped += usize::from(page(w) > page(w + 0.1) + 1.0);
                was = room;
            }
            assert_eq!(jumped, if beside { 4 } else { 2 }, "the page itself gets wider as each panel folds or goes: what `steady` is for");
            // And no window with a panel open leaves the page less than its least.
            let least: &[f32] = if beside { &[Panes::QUEUE_FROM, Panes::BOTH_FROM] } else { &[Panes::LIBRARY_FROM] };
            assert!(least.iter().all(|w| (page(*w) - PAGE).abs() < 1e-3));
        }
    }

    #[test]
    fn a_size_between_two_follows_the_room() {
        let at = |room| between(room, (300.0, 72.0), (700.0, 132.0));
        assert_eq!((at(200.0), at(300.0), at(500.0), at(700.0), at(900.0)), (72.0, 72.0, 102.0, 132.0, 132.0));
    }
}
