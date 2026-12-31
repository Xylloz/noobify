//! Settings' Overlay tab: the small window that stays on top (see `overlay`). The overlay's
//! own menu has the same choices, from the same lists.

use super::{Filter, Row, card, choice, entry, row, row_wide, segmented, switch};
use crate::barviz::BarVizKind;
use crate::overlay::{self, ghost::By, look};
use crate::{App, config};
use eframe::egui::{self, Ui};

impl App {
    pub(super) fn overlay_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        let kept = overlay::now(look::Kept::clone);
        if f.any(&[Row::Overlay, Row::OverlayLayout, Row::OverlaySurface, Row::OverlayViz, Row::OverlaySize, Row::OverlayOpacity]) {
            card(ui, |ui| look_rows(ui, &kept, f));
        }
        if f.any(&[Row::OverlayGhost, Row::OverlayHover, Row::OverlaySnap, Row::OverlayLyric, Row::OverlayThemes, Row::ToTray]) {
            card(ui, |ui| ways_rows(ui, cfg, &kept, f));
        }
    }

    /// Settings, at the overlay's tab.
    pub(crate) fn open_overlay_settings(&mut self, ctx: &egui::Context) {
        self.open(ctx, crate::Nav::Settings);
        self.settings.pick(super::Tab::Overlay);
    }
}

fn look_rows(ui: &mut Ui, kept: &look::Kept, f: Filter) {
    let d = kept.dress;
    if f.shows(Row::Overlay) {
        let e = entry(Row::Overlay);
        row(ui, e.title, e.about, |ui| {
            if switch(ui, kept.on) {
                overlay::show(!kept.on);
            }
        });
    }
    if f.shows(Row::OverlayLayout) {
        let e = entry(Row::OverlayLayout);
        row_wide(ui, e.title, e.about, |ui| pick(choice(ui, &look::Layout::ALL.map(look::Layout::name), at(&look::Layout::ALL, d.layout)), |k, i| k.dress.layout = look::Layout::ALL[i]));
    }
    if f.shows(Row::OverlaySurface) {
        let e = entry(Row::OverlaySurface);
        row_wide(ui, e.title, e.about, |ui| pick(choice(ui, &look::Surface::ALL.map(look::Surface::name), at(&look::Surface::ALL, d.surface)), |k, i| k.dress.surface = look::Surface::ALL[i]));
    }
    if f.shows(Row::OverlayViz) {
        let e = entry(Row::OverlayViz);
        row_wide(ui, e.title, e.about, |ui| pick(choice(ui, &BarVizKind::ALL.map(|k| k.1), viz(kept)), |k, i| k.viz = BarVizKind::ALL[i].2));
    }
    if f.shows(Row::OverlaySize) {
        let e = entry(Row::OverlaySize);
        row_wide(ui, e.title, e.about, |ui| pick(segmented(ui, &look::Size::ALL.map(look::Size::name), at(&look::Size::ALL, d.size)), |k, i| k.dress.size = look::Size::ALL[i]));
    }
    if f.shows(Row::OverlayOpacity) {
        let e = entry(Row::OverlayOpacity);
        row_wide(ui, e.title, opacity_note(d).unwrap_or(e.about), |ui| opacity(ui, d));
    }
}

fn ways_rows(ui: &mut Ui, cfg: &config::Config, kept: &look::Kept, f: Filter) {
    if f.shows(Row::OverlayGhost) {
        let e = entry(Row::OverlayGhost);
        // (The ways back, always in sight where it is turned on.)
        let about = if kept.click_through { crate::overlay::ways_back() } else { e.about.to_owned() };
        row(ui, e.title, &about, |ui| {
            if switch(ui, kept.click_through) {
                overlay::click_through(By::Settings);
            }
        });
    }
    let mut flag = |which: Row, on: bool, set: fn(&mut look::Kept, bool)| {
        if f.shows(which) {
            let e = entry(which);
            row(ui, e.title, e.about, |ui| {
                if switch(ui, on) {
                    overlay::change(|k| set(k, !on));
                }
            });
        }
    };
    flag(Row::OverlayHover, kept.hides(), |k, _| k.flip_hides());
    flag(Row::OverlaySnap, kept.snap, |k, on| k.snap = on);
    flag(Row::OverlayLyric, kept.lyric, |k, on| k.lyric = on);
    flag(Row::OverlayThemes, kept.with_themes, |k, on| k.with_themes = on);
    if f.shows(Row::ToTray) {
        let e = entry(Row::ToTray);
        row(ui, e.title, e.about, |ui| {
            if switch(ui, cfg.to_tray) {
                config::update(|c| c.to_tray = !cfg.to_tray);
            }
        });
    }
}

/// Which chip is lit.
pub(crate) fn at<T: PartialEq>(all: &[T], now: T) -> usize {
    all.iter().position(|a| *a == now).unwrap_or(0)
}

pub(crate) fn viz(kept: &look::Kept) -> usize {
    BarVizKind::ALL.iter().position(|k| k.0 == BarVizKind::saved(kept.viz)).unwrap_or(0)
}

/// Takes a chip that was clicked.
pub(crate) fn pick(clicked: Option<usize>, set: impl FnOnce(&mut look::Kept, usize)) {
    if let Some(i) = clicked {
        overlay::change(|k| set(k, i));
    }
}

/// Why how solid it is can't be picked, on a surface where that is so.
pub(crate) fn opacity_note(d: look::Dress) -> Option<&'static str> {
    (!d.surface.has_opacity()).then_some("Applies to Frosted Glass and Album Art Blur.")
}

/// How solid it is, in percent: seen as it is dragged.
pub(crate) fn opacity(ui: &mut Ui, d: look::Dress) {
    let mut v = d.opacity;
    ui.add_enabled_ui(d.surface.has_opacity(), |ui| {
        if ui.add(egui::Slider::new(&mut v, look::OPACITY).suffix("%")).changed() {
            overlay::change(|k| k.dress.opacity = v);
        }
    });
}
