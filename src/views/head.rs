//! A page's header as it fits: its cover and title follow the page's width and height,
//! its buttons give way in `fluid::HEAD`'s order into the page's ⋯, and what it says of
//! its list in `fluid::TOOLS`'s.

use super::*;
use crate::fluid::{HEAD, Head, TOOLS, between};

/// Between the buttons, and between what is said of the list.
pub(super) const APART: f32 = 12.0;
pub(super) const TOOLS_APART: f32 = 10.0;
/// The filter box: in full, tight, and at its least.
const FILTER: [f32; 3] = [128.0, 116.0, 104.0];

/// What a header goes by.
pub(super) struct Face {
    /// How much less room the header takes than the page has: a side panel that went
    /// gave the page room, and the header does not unfold again for it.
    pub(super) kept: f32,
    pub(super) cover: f32,
    pub(super) title: f32,
    /// The cover by the width alone: what the buttons' room goes by, so they don't come
    /// back for a low window's smaller cover.
    pub(super) cover_w: f32,
}

/// The header of a page `page` wide and `tall` high inside its frame, in a window
/// `window` wide. `round`: an artist's, met by their picture.
pub(super) fn face(window: f32, page: f32, tall: f32, round: bool) -> Face {
    const FRAME: f32 = 54.0;
    let room = fluid::steady(window, page + FRAME) - FRAME;
    let (cover, title) = if round { ((96.0, 184.0), (26.0, 44.0)) } else { ((72.0, 132.0), (22.0, 32.0)) };
    let by_w = |(least, most)| between(room, (300.0, least), (680.0, most));
    let by_h = |(least, most)| between(tall, (300.0, least), (520.0, most));
    let cover_w = by_w(cover);
    Face { kept: (page - room).max(0.0), cover: cover_w.min(by_h(cover)).round(), title: by_w(title).min(by_h(title)).round(), cover_w }
}

/// How wide each of a page's buttons is; 0 for one it doesn't have.
#[derive(Default)]
pub(super) struct Buttons {
    /// Play, and a chip that never goes ("Follow", "Save").
    pub(super) always: Vec<f32>,
    pub(super) shuffle: f32,
    pub(super) download: f32,
    pub(super) mix: f32,
    pub(super) radio: f32,
    pub(super) share: f32,
    /// "Export folder", and "Continue export" while one was left half done.
    pub(super) export: f32,
    pub(super) resume: f32,
    pub(super) add: f32,
    /// The ⋯ is there whatever folds into it.
    pub(super) more: bool,
}

/// The download button as its icon or ring alone.
pub(super) const DOWNLOAD_TIGHT: f32 = 34.0;

impl Buttons {
    fn widths(&self, row: &Row<Head>) -> f32 {
        let has = |what: Head, w: f32| if row.has(what) { w } else { 0.0 };
        let more = self.more || self.folds(row);
        let parts = [
            if self.download > 0.0 && !row.full(Head::Download) { has(Head::Download, DOWNLOAD_TIGHT) } else { self.download },
            has(Head::Shuffle, self.shuffle),
            has(Head::Mix, self.mix),
            has(Head::Radio, self.radio),
            has(Head::Share, self.share),
            // (Tight: one of the two, the one to go on with.)
            if row.full(Head::Export) || self.resume == 0.0 { has(Head::Export, self.export) } else { 0.0 },
            has(Head::Export, self.resume),
            has(Head::AddTo, self.add),
            if more { 28.0 } else { 0.0 },
        ];
        parts.into_iter().chain(self.always.iter().copied()).filter(|w| *w > 0.0).map(|w| w + APART).sum::<f32>() - APART
    }

    /// One of them is in the ⋯.
    pub(super) fn folds(&self, row: &Row<Head>) -> bool {
        [(Head::Shuffle, self.shuffle), (Head::Mix, self.mix), (Head::Radio, self.radio), (Head::Share, self.share), (Head::Export, self.export), (Head::AddTo, self.add), (Head::Download, self.download)].into_iter().any(|(what, w)| w > 0.0 && !row.has(what))
    }

    /// The buttons as they fit `room`, and what they then take of it.
    pub(super) fn fit(&self, room: f32) -> (Row<Head>, f32) {
        let row = Row::settle(HEAD, room, |row| self.widths(row));
        let w = self.widths(&row);
        (row, w)
    }
}

/// How wide each thing said of a list is; 0 for one it doesn't have.
#[derive(Default)]
pub(super) struct Tools {
    pub(super) filter: bool,
    /// The sort with its words, and as its icon.
    pub(super) sort: [f32; 2],
    pub(super) refresh: f32,
    /// The count with the list's length, and alone.
    pub(super) count: [f32; 2],
}

/// What is said of a list, as it fits.
pub(super) struct Told {
    pub(super) row: Row<Tool>,
    /// The filter box's width.
    pub(super) filter: f32,
    /// On the buttons' row, after them: while all of it fits there in full.
    pub(super) beside: bool,
    pub(super) width: f32,
}

impl Tools {
    fn widths(&self, row: &Row<Tool>) -> f32 {
        let filter = if self.filter { FILTER[(row.shown(Tool::Filter) as usize).min(2)] } else { 0.0 };
        // (The filter's chips are beside the sort, whatever its size.)
        let sort = if self.sort[0] > 0.0 { self.sort[usize::from(!row.full(Tool::Sort))] + TOOLS_APART + 24.0 } else { 0.0 };
        let count = if row.has(Tool::Count) { self.count[usize::from(!row.has(Tool::Length))] } else { 0.0 };
        let refresh = if row.has(Tool::Refresh) { self.refresh } else { 0.0 };
        ([filter, sort, count, refresh].into_iter().filter(|w| *w > 0.0).map(|w| w + TOOLS_APART).sum::<f32>() - TOOLS_APART).max(0.0)
    }

    /// As they fit a header `room` wide whose buttons take `buttons` of it. Once under
    /// the buttons they have the whole row, and give way there.
    pub(super) fn fit(&self, room: f32, buttons: f32, buttons_full: bool) -> Told {
        let full = self.widths(&Row::after(TOOLS, 0));
        if buttons_full && buttons + APART + full <= room {
            return Told { row: Row::after(TOOLS, 0), filter: FILTER[0], beside: true, width: room - buttons - APART };
        }
        let row = Row::settle(TOOLS, room, |row| self.widths(row));
        let step = (row.shown(Tool::Filter) as usize).min(2);
        // (It follows the room while it is the last to give, and is then held.)
        let spare = if row.giving(Tool::Filter) && step > 0 { (room - self.widths(&row)).clamp(0.0, FILTER[step - 1] - FILTER[step]) } else { 0.0 };
        Told { filter: FILTER[step] + spare, row, beside: false, width: room }
    }
}

/// Draws one button of the row, noting where for the test that sweeps the window's sizes.
pub(super) fn marked<R>(ui: &mut Ui, name: &'static str, shown: Shown, add: impl FnOnce(&mut Ui) -> R) -> R {
    let from = ui.cursor().left();
    let out = add(ui);
    let to = ui.cursor().left() - ui.spacing().item_spacing.x;
    // (One that went onto the next row begins at its left.)
    let from = if to < from { ui.max_rect().left() } else { from };
    if to > from {
        let rect = Rect::from_center_size(pos2((from + to) / 2.0, ui.cursor().center().y), vec2(to - from, 28.0));
        fluid::note(ui, name, shown, rect);
    }
    out
}

/// What the page's ⋯ was asked for of the buttons folded into it.
#[derive(Default)]
pub(super) struct Folded {
    pub(super) shuffle: bool,
    pub(super) download: bool,
    pub(super) mix: bool,
    pub(super) radio: bool,
    pub(super) share: bool,
    pub(super) resume: bool,
    pub(super) export: bool,
}

/// The buttons folded into the page's ⋯, as its first lines, in the order they stand in
/// the row. (What each does is the row's.)
pub(super) fn folded(ui: &mut Ui, row: &Row<Head>, b: &Buttons, mix_on: bool) -> Folded {
    let mut picked = Folded::default();
    let mut line = |what: Head, w: f32, icon: &str, words: &str, net: bool| {
        if w <= 0.0 || row.has(what) {
            return false;
        }
        let icon = egui::AtomExt::atom_size(RichText::new(icon).size(13.0).color(pal().dim), vec2(18.0, 14.0));
        let there = !net || crate::net::up();
        let hit = ui.add_enabled(there, egui::Button::new((icon, RichText::new(words)))).on_disabled_hover_text(crate::net::NEEDS).clicked();
        if hit {
            ui.close();
        }
        hit
    };
    picked.shuffle = line(Head::Shuffle, b.shuffle, icons().shuffle, "Shuffle play", false);
    picked.download = line(Head::Download, b.download, "\u{f019}", "Download", false);
    picked.mix = line(Head::Mix, b.mix, "\u{f074}", if mix_on { "Play without the mix" } else { "Play as a mix" }, false);
    picked.radio = line(Head::Radio, b.radio, "\u{f09e}", "Artist radio", true);
    picked.share = line(Head::Share, b.share, "\u{f0c1}", "Share\u{2026}", false);
    picked.resume = line(Head::Export, b.resume, "\u{f07c}", "Continue export", false);
    picked.export = line(Head::Export, b.export, "\u{f07c}", "Export folder", false);
    picked
}

impl App {
    /// An export of this page's list left half done: what its button says on hover, with
    /// how many are there already (counted off this thread, once a visit).
    pub(super) fn resume_export(&mut self, ctx: &egui::Context) -> Option<String> {
        let visit = self.visit;
        let mut said = None;
        let page_title = self.page.title.trim_matches('"').trim();
        let page_key = crate::export_page_key(self.nav.as_ref(), page_title);
        if !self.export_picking
            && self.export_job.is_none()
            && let Some(pending) = self.pending_export.as_ref().filter(|p| p.matches(&page_key, page_title))
        {
            let track_len = self.page.tracks.len();
            let cached = self.pending_export_seen.as_ref().and_then(|(v, n, dir, fmt, ok, ex)| {
                (*v == visit && *n == track_len && *dir == pending.target_dir && *fmt == pending.format).then_some((*ok, *ex))
            });
            let (dir_exists, existing) = match cached {
                Some(res) => res,
                None => {
                    let in_flight = self.pending_export_checking.as_ref().is_some_and(|(v, n, dir, fmt)| {
                        *v == visit && *n == track_len && *dir == pending.target_dir && *fmt == pending.format
                    });
                    if !in_flight {
                        let target_dir = pending.target_dir.clone();
                        let format = pending.format;
                        self.pending_export_checking = Some((visit, track_len, target_dir.clone(), format));
                        let tracks = self.page.tracks.clone();
                        let tx = self.tx.clone();
                        let wake = ctx.clone();
                        crate::pool::spawn(move || {
                            let dir_exists = target_dir.is_dir();
                            let existing = if dir_exists { crate::export::count_existing_tracks(&target_dir, &tracks, format) } else { 0 };
                            let _ = tx.send(crate::Msg::PendingExportCount {
                                visit,
                                tracks_len: track_len,
                                target_dir,
                                format,
                                dir_exists,
                                existing,
                            });
                            wake.request_repaint();
                        });
                    }
                    (false, 0)
                }
            };
            if dir_exists {
                let (dir, kind) = (pending.target_dir.display(), pending.format.label());
                said = Some(if existing > 0 {
                    format!("Resume exporting to {dir} ({kind}) \u{2014} {existing} of {track_len} already exported and will be skipped")
                } else {
                    format!("Resume exporting to {dir} ({kind}) \u{2014} existing files will be skipped")
                });
            }
        }
        // (What it says, for an e2e test.)
        #[cfg(feature = "e2e")]
        crate::e2e::shown("continue", said.as_deref().unwrap_or(""));
        said
    }

    /// Share was clicked: what its popover shows of this page's list.
    pub(super) fn look_at_share(&mut self) {
        let visit = self.visit;
        let list = crate::share::list_share_as(self.page.title.trim_matches('"'), &self.page.tracks, self.share_mix().as_ref(), config::load().share_names);
        // (Sharing or deleting this one still: left to finish, as it was.)
        if !share_shown(self.share_seen.as_ref(), visit).is_some_and(|s| s.key == list.key && s.busy) {
            let link = crate::share::active(&list.key, crate::now_secs());
            self.share_seen = Some(crate::ShareSeen { key: list.key, kept: list.kept, skipped: list.skipped, named: list.named, link, busy: false, copied_at: None, visit });
        }
    }

    /// The playlists to keep all of the page's songs in.
    pub(super) fn save_all_choices(&self, ui: &mut Ui) -> Option<Act> {
        let all = &self.page.tracks;
        let name = self.page.title.trim_matches('"').to_owned();
        ui.label(RichText::new(format!("Save all {} to a playlist", all.len())).color(pal().dim));
        // (A new playlist of a shared list's songs plays by its mix too; one already kept
        // keeps its own.)
        playlist_choices(ui, &self.playlists, &name, || all.clone()).map(|pick| match pick {
            Act::Ask(d) => Act::Ask(NameDialog { mix: self.page.shared_mix.clone(), ..d }),
            pick => pick,
        })
    }

    /// How wide `download_button` is with its words.
    pub(super) fn download_w(&self, ui: &Ui) -> f32 {
        use crate::downloads::Button;
        let font = FontId::new(12.5, egui::TextStyle::Button.resolve(ui.style()).family);
        let wide = |words: String| ui.painter().layout_no_wrap(words, font.clone(), pal().text).size().x;
        let key = self.nav.as_ref().and_then(crate::page_key);
        let kept = key.as_ref().is_some_and(|k| config::load().kept_pages.contains(k));
        let (tally, ..) = self.page_tally();
        match crate::downloads::button(kept, tally, if kept { crate::downloads::hold() } else { None }) {
            Button::Plain => wide("\u{f019}  Download".to_owned()) + 24.0,
            Button::Here => wide(concat!("On ", crate::os::this_pc!()).to_owned()) + 46.0,
            Button::Kept(words, _) => wide(words) + 46.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long playlist's header, from a wide page to the narrowest: buttons and tools
    /// only ever give way, and always fit.
    #[test]
    fn a_header_only_ever_folds_as_the_page_gets_narrower() {
        for resume in [0.0, 128.0] {
            let b = Buttons { always: vec![38.0, 25.0], download: 104.0, mix: 44.0, share: 58.0, export: 120.0, resume, add: 28.0, more: true, ..Default::default() };
            let t = Tools { filter: true, sort: [104.0, 24.0], refresh: 26.0, count: [190.0, 84.0] };
            let mut was: Option<(usize, usize, bool, f32)> = None;
            for tenth in (2050..=20000).rev() {
                let room = tenth as f32 / 10.0;
                let (row, w) = b.fit(room);
                assert!(w <= room, "{room}: the buttons take {w}");
                let told = t.fit(room, w, row.taken() == 0);
                let tw = t.widths(&told.row) - FILTER[(told.row.shown(Tool::Filter) as usize).min(2)] + told.filter;
                assert!(tw <= told.width + 0.01, "{room}: the tools take {tw} of {}", told.width);
                if let Some((taken, told_taken, beside, filter)) = was {
                    assert!(row.taken() >= taken && told.row.taken() >= told_taken && (beside || !told.beside) && told.filter <= filter + 0.01, "{room}");
                }
                was = Some((row.taken(), told.row.taken(), told.beside, told.filter));
            }
            assert!(b.fit(1000.0).0.taken() == 0 && b.fit(205.0).0.taken() > 3);
        }
    }

    #[test]
    fn a_cover_and_title_follow_the_page() {
        let wide = face(1440.0, 1100.0, 700.0, false);
        assert_eq!((wide.cover, wide.title, wide.kept), (132.0, 32.0, 0.0));
        let least = face(360.0, 306.0, 700.0, false);
        assert!(least.cover < 74.0 && least.title < 23.0);
        // A low window's cover is smaller, and its buttons' room is what it was.
        let low = face(1440.0, 1100.0, 300.0, false);
        assert_eq!((low.cover, low.cover_w), (72.0, 132.0));
        // The queue went, and the page got wider: the header stays as it was.
        assert!(face(1253.0, 1253.0 - 280.0 - 54.0, 700.0, false).kept > 200.0);
    }
}
