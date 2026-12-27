//! A listener's stats on one card: who they are, how much they listened this month, their
//! streak, their top artists, songs and album, and a playlist of theirs they show off.
//! It is drawn the same wherever it goes: a friend's, in a listening party (see
//! `member_stats`), and, one day, on a Discord profile or as a picture to share. So it
//! draws itself whole, background and all, from a `Card` alone: nothing of the page
//! it sits on.

use crate::theme::{self, pal};
use crate::views::{cover, face, font_in, icon_at, text_in};
use crate::{Kind, Nav};
use eframe::egui::{self, Align2, CornerRadius, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

/// What the card shows, each part only when there is one (and the listener shows it).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Card {
    /// The span it covers (the last 30 days, or all time). Never sent: a friend's card
    /// is always the last 30 days' (see `member_stats`).
    #[serde(skip)]
    pub span: Span,
    /// The span's top artists and songs, three at most, the first first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Pick>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub songs: Vec<Pick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<Pick>,
    /// The span's listening: hours, and plays (every listen, a song heard twice twice:
    /// "Plays", as the Stats page counts them, never "Songs", which it counts apart).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plays: Option<u64>,
    /// Days in a row they listened, up to today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streak: Option<u32>,
    /// The day of their first listen (days since 1970, UTC).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The playlist they show off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<Pick>,
    /// The day it was made (local, days since 1970): what "This week" and "2026 in
    /// music" are of. Never sent.
    #[serde(skip)]
    pub today: i64,
    /// What one's own card tells besides (see `Rich`). Never sent to a friend: a
    /// friend's card is what their Settings say they show, and no more.
    #[serde(skip)]
    pub rich: Rich,
}

/// An artist, song, album or playlist on the card: its name, who it is by (nothing for
/// an artist), and its cover's web address.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Pick {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
}

/// The listening a card covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    /// This week: Monday to today, local time (on a Sunday, the whole week: its recap).
    Week,
    /// The last 30 days, today among them.
    #[default]
    Month,
    /// This calendar year, to today: "2026 in music".
    Year,
    AllTime,
}

impl Span {
    /// Every span one's own card can cover, in the order its switch shows them.
    pub const ALL: [Span; 4] = [Span::Week, Span::Month, Span::Year, Span::AllTime];

    /// As the card's heading over its figures says it.
    pub fn label(self) -> &'static str {
        match self {
            Span::Week => "This week",
            Span::Month => "This month (30d)",
            Span::Year => "This year",
            Span::AllTime => "All-Time",
        }
    }

    /// As one's own card's switch says it, beside that heading.
    fn short(self) -> &'static str {
        match self {
            Span::Week => "Week",
            Span::Month => "30d",
            Span::Year => "Year",
            Span::AllTime => "All",
        }
    }

    /// The first and last local day (since 1970) it covers on `today`, `first` being
    /// the day of the first listen there is (for all time).
    pub fn days(self, today: i64, first: Option<i64>) -> (i64, i64) {
        let from = match self {
            Span::Week => today - crate::stats::weekday(today) as i64,
            Span::Month => today - 29,
            Span::Year => crate::stats::from_civil(crate::stats::civil(today).0, 1, 1),
            // (A brand-new listener's all time is today alone.)
            Span::AllTime => first.unwrap_or(today).min(today),
        };
        (from, today)
    }
}

impl Card {
    /// Whether there is nothing on it: they show nothing, or have listened to nothing.
    /// (What it tells besides, `rich`, is told only beside what it shows: a card that
    /// shows nothing tells nothing.)
    pub fn is_empty(&self) -> bool {
        *self == Card { span: self.span, today: self.today, rich: self.rich.clone(), ..Card::default() }
    }

    /// The card's title as a picture of it says it large: "This week", "This month",
    /// "2026 in music" (never another company's name for a year's recap), "All-time".
    pub fn title(&self) -> String {
        match self.span {
            Span::Week => "This week".to_owned(),
            Span::Month => "This month".to_owned(),
            Span::Year => format!("{} in music", crate::stats::civil(self.today).0),
            Span::AllTime => "All-time".to_owned(),
        }
    }
}

// ---- What one's own card tells besides ----

/// What one's own card tells besides its figures and tops, each only where there is
/// enough listening for it to be true (see each one's rules, in `stats::rich`):
/// nothing here is ever a claim made of a handful of plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    /// When in the day they listen.
    pub rhythm: Option<Rhythm>,
    /// Where it was played from, by share of the time listened: (place, percent), the
    /// most first, three at most. A file of their own is "Local files", never named.
    pub sources: Vec<(&'static str, u8)>,
    /// The song played most in one day, three times or more: it, how often, the day.
    pub on_repeat: Option<(Pick, u32, i64)>,
    /// The song first heard in the span played most (twice or more), and how many
    /// songs were first heard in it.
    pub find: Option<(Pick, u32)>,
    /// The longest run of days in a row in the span, when longer than the streak now.
    pub best_streak: Option<u32>,
    /// The largest round count of plays and of hours reached: "1,000 plays".
    pub milestones: Vec<String>,
    /// The families of sound they play (`dig::FAMILIES`), by share of the time whose
    /// sound is known here: (family, percent), the most first, three at most.
    pub dna: Vec<(&'static str, u8)>,
    /// The fine styles kept here of what they play most ("Deep House"), three at most.
    pub styles: Vec<String>,
    /// How much of the time listened has a known sound, in percent (what the sound
    /// is told from: see `stats::rich`).
    pub coverage: u8,
}

/// When in the day someone listens: their plays by the local hour each began in, what
/// that makes them, and the hour they play most in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rhythm {
    pub hours: [u32; 24],
    pub who: Personality,
    pub peak: usize,
}

/// What the hours someone listens in make them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Personality {
    /// Most of it from 11 PM to 5 AM.
    NightOwl,
    /// From 5 AM to 11 AM.
    EarlyBird,
    /// From 11 AM to 5 PM.
    Daytime,
    /// From 5 PM to 11 PM.
    Evening,
    /// No part of the day has most of it.
    AllDay,
}

impl Personality {
    pub fn name(self) -> &'static str {
        match self {
            Personality::NightOwl => "Night Owl",
            Personality::EarlyBird => "Early Bird",
            Personality::Daytime => "Daytime Listener",
            Personality::Evening => "Evening Listener",
            Personality::AllDay => "Round the Clock",
        }
    }
}

/// The fewest plays, and days with any, that a rhythm is told from: fewer is no rhythm.
pub const RHYTHM_PLAYS: u32 = 20;
pub const RHYTHM_DAYS: u32 = 3;
/// The share of the plays a part of the day must have to name someone by it.
pub const RHYTHM_MOST: f32 = 0.40;
/// The share two parts side by side must have together to name someone by the one
/// their peak is in, when no part leads (see `Rhythm::of`).
pub const RHYTHM_PAIR: f32 = 0.60;

impl Rhythm {
    /// The rhythm of plays by local hour (`hours`) over `days` days with any: `None`
    /// for fewer than `RHYTHM_PLAYS` plays or `RHYTHM_DAYS` days.
    pub fn of(hours: [u32; 24], days: u32) -> Option<Rhythm> {
        let plays: u32 = hours.iter().sum();
        if plays < RHYTHM_PLAYS || days < RHYTHM_DAYS {
            return None;
        }
        // The day in four parts of six hours, from 11 PM, 5 AM, 11 AM and 5 PM.
        let parts = [23usize, 5, 11, 17].map(|start| (0..6).map(|k| hours[(start + k) % 24]).sum::<u32>());
        let most = *parts.iter().max().expect("four parts");
        // The hour played most; of those tied, the one with most around it, then the earliest.
        let around = |h: usize| hours[(h + 23) % 24] + hours[(h + 1) % 24];
        let peak = (0..24).max_by(|a, b| (hours[*a], around(*a)).cmp(&(hours[*b], around(*b))).then(b.cmp(a))).expect("24 hours");
        let names = [Personality::NightOwl, Personality::EarlyBird, Personality::Daytime, Personality::Evening];
        let leads = parts.iter().filter(|p| **p == most).count() == 1 && (most as f32) >= RHYTHM_MOST * plays as f32;
        // Two parts side by side holding most of it (the evening running into the night),
        // tied or neither at 40%: the part their peak is in, not "Round the Clock".
        let mut ranked = [0usize, 1, 2, 3];
        ranked.sort_by(|a, b| parts[*b].cmp(&parts[*a]).then(a.cmp(b)));
        let (first, second) = (ranked[0], ranked[1]);
        let side_by_side = (first + 4 - second) % 4 == 1 || (second + 4 - first) % 4 == 1;
        let peak_part = (peak + 1) % 24 / 6;
        let who = if leads {
            names[parts.iter().position(|p| *p == most).expect("the most")]
        } else if side_by_side && parts[ranked[2]] < parts[second] && ((parts[first] + parts[second]) as f32) >= RHYTHM_PAIR * plays as f32 && (peak_part == first || peak_part == second) {
            names[peak_part]
        } else {
            Personality::AllDay
        };
        Some(Rhythm { hours, who, peak })
    }
}

/// What one's own card tells besides, as a test run's pictures show it (see
/// `poster::golden_start`): a night owl of 23:00, mostly on YouTube, mostly electronic.
pub(crate) fn demo_rich(today: i64, art: Option<String>) -> Rich {
    let mut hours = [0u32; 24];
    for (h, n) in [(8, 2), (12, 3), (17, 4), (19, 6), (20, 8), (21, 11), (22, 16), (23, 21), (0, 14), (1, 7), (2, 3)] {
        hours[h] = n;
    }
    Rich {
        rhythm: Rhythm::of(hours, 7),
        sources: vec![("YouTube", 58), ("Local files", 24), ("SoundCloud", 18)],
        on_repeat: Some((Pick { name: "Pink + White".into(), by: "Frank Ocean".into(), art }, 9, today - 3)),
        find: None,
        best_streak: None,
        milestones: Vec::new(),
        dna: vec![("Electronic", 46), ("Funk & soul", 31), ("Hip-hop", 23)],
        styles: vec!["Deep House".into(), "Neo Soul".into(), "Boom Bap".into()],
        coverage: 84,
    }
}

/// The places as `Rich::sources` says them, shares of the time: "58% YouTube · 24%
/// Local files · 18% SoundCloud".
pub fn sources_said(sources: &[(&str, u8)]) -> String {
    sources.iter().map(|(place, pct)| format!("{pct}% {place}")).collect::<Vec<_>>().join(" \u{b7} ")
}

/// Whole percents of `parts` that add up to 100 (the largest remainders rounded up),
/// in their order; all 0 when they add up to nothing.
pub fn percents(parts: &[u64]) -> Vec<u8> {
    let total: u64 = parts.iter().sum();
    if total == 0 {
        return vec![0; parts.len()];
    }
    let exact: Vec<(u64, u64)> = parts.iter().map(|p| ((p * 100) / total, (p * 100) % total)).collect();
    let mut out: Vec<u8> = exact.iter().map(|(whole, _)| *whole as u8).collect();
    let short = 100 - exact.iter().map(|(whole, _)| whole).sum::<u64>();
    // The largest remainders get the points left over (of those tied, the first).
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| exact[*b].1.cmp(&exact[*a].1).then(a.cmp(b)));
    for i in order.into_iter().take(short as usize) {
        out[i] += 1;
    }
    out
}

/// Whose card it is: their name and picture, as the party knows them; and whether it is
/// the listener's own (which says "you", never "they").
pub struct Who<'a> {
    pub name: &'a str,
    pub pic: Option<&'a std::sync::Arc<Vec<u8>>>,
    pub own: bool,
}

/// What the card holds below its owner's name.
pub enum Body<'a> {
    Card(&'a Card),
    /// Their noobify is being asked.
    Asking,
    /// A word in place of the stats (they keep them to themselves, or couldn't be
    /// reached): an icon, a line, a quieter line, and a button's words, if it has one.
    Note { icon: &'static str, title: &'a str, sub: &'a str, button: Option<&'a str> },
}

/// What was done on the card.
pub enum Did {
    /// One of its artists or its playlist was clicked: where it leads.
    Go(Nav),
    /// One of its songs: played, as a song clicked on the Stats page is (see `song_of`).
    Play(crate::api::Track),
    /// Its album, by its artist and title: its page, as an album clicked on the Stats
    /// page (found by name: see `App::open_album_named`).
    Album(String, String),
    /// Its note's button.
    Button,
    /// On one's own card (see `show_own`): the span it covers picked.
    Span(Span),
    /// On one's own card: its picture, copied or saved (see `poster`).
    Picture(crate::poster::Want),
    /// On one's own card: the shape its picture is made in, picked.
    Format(crate::poster::Format),
    /// On one's own card: the colours its picture is made in, picked.
    Skin(crate::poster::Skin),
    /// On a friend's card: their songs and this listener's, blended, to queue.
    Blend(Vec<crate::api::Track>),
    /// On one's own card: shared as a link of its own (see `web_card`), after a preview.
    ShareLink,
}

/// What this listener and a friend have in common, worked out here from the friend's
/// card as it came and this PC's own listening (see `member_stats::taste`): nothing
/// more is asked of anyone, nor sent.
#[derive(Clone)]
pub struct Taste {
    /// How much of what tops their card this listener plays too, 0 to 100.
    pub pct: u8,
    /// The artists on their card this listener plays too, as their card names them.
    pub artists: Vec<String>,
    /// Their songs and this listener's, one and one, to queue (`Did::Blend`).
    pub blend: Vec<crate::api::Track>,
}

/// The month a day (since 1970) is in, in words: "March 2024".
pub fn month_name(day: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, _) = crate::stats::civil(day);
    format!("{} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])
}

/// Hours as the card says them: "12.4 h", "36 h".
fn hours(h: f64) -> String {
    format!("{} h", hours_figure(h))
}

/// Hours as a figure: in tenths under 10 (as they round), whole from there: "9.9",
/// "10" (never "10.0", for 9.96), "1,284". The same as its link's page says them
/// (`web_card::stats`).
pub(crate) fn hours_figure(h: f64) -> String {
    if h < 9.95 { format!("{h:.1}") } else { thousands(h.round() as u64) }
}

/// What one's own card has that a friend's hasn't (see `show_own`): its picture being
/// made (`making`) or just `copied`, and whether the card is `shared` in parties.
#[derive(Default)]
pub struct Tools {
    pub making: Option<crate::poster::Want>,
    pub copied: bool,
    pub shared: bool,
    /// The shape and the colours its picture is made in, as picked: the card itself
    /// keeps the window's colours and its own shape, and its picture's menu shows the
    /// picture as picked (see `small_picture`).
    pub made: crate::poster::Made,
    /// The cover whose colours the picture can be made in (see `album_cover`).
    pub album: Option<String>,
}

/// The cover a card's picture takes its colours from, when made in an album's: its top
/// album's, else its first cover on the web.
pub fn album_cover(card: &Card) -> Option<String> {
    card.album.iter().chain(&card.songs).chain(&card.artists).find_map(|p| p.art.clone().filter(|a| a.starts_with("https://")))
}

/// The card, as wide as `ui` has room for (it reads best from 300 points to 380).
/// Whatever was clicked on it, if anything.
#[cfg(test)]
pub fn show(ui: &mut Ui, who: &Who, body: &Body) -> Option<Did> {
    show_with(ui, who, body, None, None)
}

/// A friend's card with what this listener and they have in common over its figures
/// (see `Taste`), when there is enough to tell.
pub fn show_matched(ui: &mut Ui, who: &Who, body: &Body, taste: Option<&Taste>) -> Option<Did> {
    show_with(ui, who, body, None, taste)
}

/// One's own card: the same card, with the span it covers picked beside its figures'
/// heading, and at its foot, under a hairline, its picture copied or saved (and the
/// word that only they see it, when it isn't shared in parties). One card: the span
/// and the picture were a second one under it. Never taller than the window: what is
/// between its name and its foot scrolls when the window is too low for all of it.
pub fn show_own(ui: &mut Ui, who: &Who, card: &Card, tools: &Tools) -> Option<Did> {
    show_with(ui, who, &Body::Card(card), Some(tools), None)
}

/// The room kept between one's own card and the window's edges, above and below (so
/// that a card with all it can hold, shared in parties, is whole in a window 720 high).
const WINDOW_MARGIN: f32 = 6.0;

/// How far what scrolls on one's own card fades into the card at an edge it goes on past.
const FADE: f32 = 22.0;

/// What scrolls on one's own card fading into the card (`bg`) over `tall` points at
/// `y`, across `across`: gone at `y`, whole `tall` points from it (up, for `tall` under 0).
fn fade(across: egui::Rangef, y: f32, tall: f32, bg: egui::Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for (at, colour) in [(y, bg), (y + tall, egui::Color32::TRANSPARENT)] {
        mesh.colored_vertex(pos2(across.min, at), colour);
        mesh.colored_vertex(pos2(across.max, at), colour);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    egui::Shape::mesh(mesh)
}

fn show_with(ui: &mut Ui, who: &Who, body: &Body, tools: Option<&Tools>, taste: Option<&Taste>) -> Option<Did> {
    let p = pal();
    let width = ui.available_width();
    let pad = 14.0;
    let round = CornerRadius::same(12);
    // The background is laid first and sized once all that is on it is placed.
    let back = ui.painter().add(egui::Shape::Noop);
    let band = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let mut did = None;
    let inner = ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(pad);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(width - 2.0 * pad);
                header(ui, who, body);
                if let (Body::Card(_), Some(taste), false) = (body, taste, who.own)
                    && let Some(blend) = matched(ui, who, taste)
                {
                    did = Some(Did::Blend(blend));
                }
                match (body, tools) {
                    // (What the tops ask, or the blend asked for over them: never one over the other's.)
                    (Body::Card(card), None) => did = figures_and_tops(ui, card, who.own, false).or(did.take()),
                    (Body::Card(card), Some(tools)) => {
                        // All of it where the window has the room; else its foot stays
                        // in the window and what is over it scrolls: by the wheel, a
                        // drag, or the page's own keys. With no bar: the card keeps no
                        // room for one, so egui drew it over the card's last column (the
                        // span's "All", the third figure), ten points wide and in the
                        // words' own colour once pointed at. The fade at its foot says
                        // that it goes on.
                        let around = pad + HEADER + HEADER_GAP + footer_tall(ui, tools) + pad;
                        let most = (ui.ctx().content_rect().height() - 2.0 * WINDOW_MARGIN - around).max(120.0);
                        let by = keyed(ui.ctx(), most);
                        let scrolled = egui::ScrollArea::vertical().id_salt("own stats card").max_height(most).min_scrolled_height(most).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                            if let Some(by) = by {
                                ui.scroll_with_delta(vec2(0.0, by));
                            }
                            figures_and_tops(ui, card, true, true)
                        });
                        let edge = egui::Rangef::new(top.x + 1.0, top.x + width - 1.0);
                        // Where it goes on past an edge, it fades into the card there:
                        // a heading is never cut through. (On the card in the window
                        // alone: its picture is drawn whole, by `poster`.)
                        let (seen, at) = (scrolled.inner_rect, scrolled.state.clamped_offset().y);
                        // (Said for whoever gives the page's keys out: with more than is
                        // in sight the keys are the card's, else the page's behind it.)
                        let more = scrolled.content_size.y > seen.height() + 0.5;
                        let frame = ui.ctx().cumulative_frame_nr();
                        ui.ctx().data_mut(|d| d.insert_temp(scrolls_id(), (frame, more)));
                        if more {
                            crate::keys::card_took_page_keys(ui.ctx());
                        }
                        if at > 0.5 {
                            ui.painter().add(fade(edge, seen.top(), FADE, p.bg.to_opaque()));
                        }
                        if scrolled.content_size.y - at > seen.height() + 0.5 {
                            ui.painter().add(fade(edge, seen.bottom(), -FADE, p.bg.to_opaque()));
                        }
                        did = scrolled.inner;
                        if let Some(pressed) = footer(ui, tools, edge, who, card) {
                            did = Some(pressed);
                        }
                    }
                    (Body::Asking, _) => {
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
                        egui::Spinner::new().size(20.0).color(p.dim).paint_at(ui, Rect::from_center_size(rect.center() - vec2(0.0, 10.0), vec2(20.0, 20.0)));
                        ui.painter().text(rect.center() + vec2(0.0, 20.0), Align2::CENTER_CENTER, format!("Asking {}'s noobify…", who.name), FontId::proportional(12.5), p.dim);
                        ui.ctx().request_repaint();
                    }
                    (Body::Note { icon, title, sub, button }, _) => {
                        if note(ui, icon, title, sub, *button) {
                            did = Some(Did::Button);
                        }
                    }
                }
            });
        });
        ui.add_space(pad);
    });
    let rect = Rect::from_min_size(top, vec2(width, inner.response.rect.height()));
    ui.painter().set(back, egui::epaint::RectShape::new(rect, round, p.bg.to_opaque(), Stroke::new(1.0, p.border), egui::StrokeKind::Inside));
    // The name's part of the card in a wash of the accent, as a join card is, with a
    // hairline under it.
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), (pad + HEADER + 7.0).min(rect.height()))).shrink(1.0);
    let head_round = CornerRadius { nw: 11, ne: 11, sw: 0, se: 0 };
    ui.painter().set(band, egui::Shape::Vec(vec![egui::Shape::rect_filled(head, head_round, p.accent2.gamma_multiply(0.09)), egui::Shape::hline(head.x_range(), head.bottom(), Stroke::new(1.0, p.border))]));
    did
}

/// How far the page's own keys move what scrolls on one's own card, `tall` points of it
/// in sight: PgDn and PgUp a screen less a little, Home and End to its top and its end
/// (see `keys::Act::ScrollDown`). Only while they are the card's: not under a menu,
/// its own or any other, nor under a window open over the card (see
/// `keys::give_page_keys`).
fn keyed(ctx: &egui::Context, tall: f32) -> Option<f32> {
    use crate::keys::Act;
    // (Nor in the frame a menu opens in, before the card is drawn: as the page asks.)
    if egui::Popup::is_any_open(ctx) {
        return None;
    }
    let (page, all) = ((tall * 0.9).max(40.0), 100_000.0);
    crate::keys::card_keys(ctx).into_iter().find_map(|act| match act {
        Act::ScrollDown => Some(-page),
        Act::ScrollUp => Some(page),
        Act::ScrollTop => Some(all),
        Act::ScrollEnd => Some(-all),
        _ => None,
    })
}

/// Where it is kept whether one's own card, as last drawn, had more than was in sight.
fn scrolls_id() -> egui::Id {
    egui::Id::unique("own stats card: scrolls")
}

/// Whether one's own card, drawn this frame, has more on it than is in sight: none if
/// it wasn't drawn this frame.
pub(crate) fn scrolls_this_frame(ctx: &egui::Context) -> Option<bool> {
    ctx.data(|d| d.get_temp::<(u64, bool)>(scrolls_id())).filter(|(frame, _)| *frame == ctx.cumulative_frame_nr()).map(|(_, more)| more)
}

/// The menu of one's own card's picture: by an id of its own, so that the card can
/// tell it from every other menu in the window.
fn picture_menu() -> egui::Id {
    egui::Id::unique("own stats card: its picture's menu")
}

/// Whether one's own card's picture's menu is open: a press or Escape is the menu's
/// first, then the card's (see `member_stats::show`). No other menu: one opened by a
/// button drawn before the card would keep the card standing behind it.
pub(crate) fn picture_menu_open(ctx: &egui::Context) -> bool {
    egui::Popup::is_id_open(ctx, picture_menu())
}

/// How tall the name's part of the card is, below its padding.
const HEADER: f32 = 46.0;

/// The room under the name's part before a card's first heading (which brings its own
/// room above it: see `label`).
const HEADER_GAP: f32 = 8.0;

/// Their picture and name, and since when they listen with noobify.
fn header(ui: &mut Ui, who: &Who, body: &Body) {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
    let mark = Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(42.0, 42.0));
    ui.painter().circle_stroke(mark.center(), 22.5, Stroke::new(1.5, p.accent2.gamma_multiply(0.6)));
    face(ui, mark, who.name, who.pic);
    let left = mark.right() + 12.0;
    let since = match body {
        Body::Card(card) => card.since.map(|d| format!("Listening since {}", month_name(d))),
        _ => None,
    };
    let words = Rect::from_min_max(pos2(left, rect.top()), rect.max);
    let sub = since.unwrap_or_else(|| "Listening stats".to_owned());
    font_in(ui, words.with_max_y(rect.center().y + 1.0), who.name, FontId::new(17.0, theme::bold()), p.text);
    text_in(ui, words.with_min_y(rect.center().y + 1.0), &sub, 12.0, p.dim);
    // (A word in place of the stats has no heading over it: the room is its own.)
    ui.add_space(if matches!(body, Body::Card(_)) { HEADER_GAP } else { 16.0 });
}

/// How tall the taste match over a friend's figures is.
const MATCHED: f32 = 58.0;

/// What this listener and a friend have in common, in a well over the friend's figures:
/// the share, the artists both play, and the blend to queue. The blend, when its
/// button was pressed.
#[cfg(test)]
#[test]
fn what_both_play_is_named_as_far_as_it_fits() {
    let names: Vec<String> = ["Vela", "Mono Harbor", "The Lamplighters"].map(String::from).to_vec();
    let within = |most: usize| move |line: &str| line.chars().count() <= most;
    assert_eq!(both_play(&names, within(80)), "In common: Vela, Mono Harbor, The Lamplighters");
    assert_eq!(both_play(&names, within(40)), "In common: Vela, Mono Harbor and 1 more");
    assert_eq!(both_play(&names, within(30)), "In common: Vela and 2 more");
    assert_eq!(both_play(&names, within(10)), "3 artists in common");
    assert_eq!(both_play(&names[..1], within(10)), "1 artist in common");
    assert_eq!(both_play(&[], within(10)), "No artist in common yet");
}

/// What a friend's card says they and this listener both play, whole in the room
/// `fits` says: every name, or as many as fit and how many more, or only how many.
fn both_play(names: &[String], fits: impl Fn(&str) -> bool) -> String {
    if names.is_empty() {
        return "No artist in common yet".to_owned();
    }
    let n = names.len();
    (1..=n)
        .rev()
        .map(|k| format!("In common: {}{}", names[..k].join(", "), if k < n { format!(" and {} more", n - k) } else { String::new() }))
        .find(|line| fits(line))
        .unwrap_or_else(|| if n == 1 { "1 artist in common".to_owned() } else { format!("{n} artists in common") })
}

fn matched(ui: &mut Ui, who: &Who, taste: &Taste) -> Option<Vec<crate::api::Track>> {
    let p = pal();
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), MATCHED), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, p.hover.gamma_multiply(0.55));
    let inner = rect.shrink2(vec2(12.0, 9.0));
    let button = "Blend queue";
    let button_w = crate::views::pill_width(ui, button);
    let words = inner.with_max_x(inner.right() - button_w - 10.0);
    let pct = format!("{}%", taste.pct);
    let drawn = crate::poster::figure(ui, pos2(words.left(), words.top() + 10.0), Align2::LEFT_CENTER, &pct, FontId::new(19.0, theme::bold()), p.accent);
    text_in(ui, Rect::from_min_max(pos2(drawn.right() + 6.0, words.top() + 1.0), pos2(words.right(), words.top() + 19.0)), "taste match", 12.0, p.dim);
    let room = words.width();
    let both = both_play(&taste.artists, |line| ui.painter().layout_no_wrap(line.to_owned(), FontId::proportional(11.5), p.text).size().x <= room);
    text_in(ui, Rect::from_min_max(pos2(words.left(), words.bottom() - 16.0), words.max), &both, 11.5, p.text);
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(inner.right() - button_w, inner.top()), inner.max)).layout(egui::Layout::right_to_left(egui::Align::Center)));
    // (As many as would go: a party guest's only those the host can take.)
    let goes = crate::member_stats::blend_goes(&taste.blend, crate::along::host_takes_songs(), crate::along::can_ask);
    let hint = blend_hint(goes, first_word(who.name), crate::along::host_takes_songs().is_some());
    let pressed = crate::views::pill_enabled(&mut place, button, false, taste.blend.len() >= 2, &hint, "Not enough songs to blend yet").clicked();
    ui.add_space(2.0);
    pressed.then(|| taste.blend.clone())
}

/// What Blend queue says it does, under the pointer: as many songs as would go.
fn blend_hint(goes: usize, whose: &str, guest: bool) -> String {
    match goes {
        0 if guest => "None of these songs can go to the host yet".to_owned(),
        0 => "Nothing to blend yet".to_owned(),
        1 => format!("Queue 1 song: {whose}'s top songs and yours"),
        n => format!("Queue {n} songs: {whose}'s top songs and yours, one and one"),
    }
}

/// The first word of a name.
fn first_word(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// A word in place of the stats. True when its button was pressed.
fn note(ui: &mut Ui, icon: &str, title: &str, sub: &str, button: Option<&str>) -> bool {
    let p = pal();
    // The words wrap rather than cut off, so a long name or a big font still reads in full.
    let width = ui.available_width();
    let wrap = (width - 62.0).max(40.0);
    let title = ui.painter().layout(title.to_owned(), FontId::new(13.5, theme::bold()), p.text, wrap);
    let sub = ui.painter().layout(sub.to_owned(), FontId::proportional(12.0), p.dim, wrap);
    let tall = (title.size().y + 3.0 + sub.size().y + 18.0).max(58.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
    let well = rect.shrink2(vec2(0.0, 2.0));
    ui.painter().rect_filled(well, 10.0, p.hover.gamma_multiply(0.55));
    let mark = pos2(well.left() + 26.0, well.center().y);
    ui.painter().circle_filled(mark, 15.0, p.accent2.gamma_multiply(0.2));
    icon_at(ui, mark, icon, 13.0, p.accent2);
    let top = well.center().y - (title.size().y + 3.0 + sub.size().y) / 2.0;
    let left = mark.x + 26.0;
    let below = top + title.size().y + 3.0;
    ui.painter().galley(pos2(left, top), title, p.text);
    ui.painter().galley(pos2(left, below), sub, p.dim);
    let Some(button) = button else { return false };
    ui.add_space(10.0);
    let mut pressed = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let resp = ui.add(egui::Button::new(egui::RichText::new(button).size(12.5)).corner_radius(14.0).min_size(vec2(0.0, 28.0)));
        pressed = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    });
    pressed
}

/// What an empty card says under "Nothing to show yet": of one's `own`, to them;
/// of a friend's, of them.
pub(crate) fn empty_note(span: Span, own: bool) -> &'static str {
    match (own, span) {
        (true, Span::AllTime) => "Play some music and your stats show up here",
        (true, Span::Week) => "Nothing played this week yet",
        (true, Span::Month) => "Nothing played in the last 30 days yet",
        (true, Span::Year) => "Nothing played this year yet",
        (false, Span::AllTime) => "No listening they share yet",
        (false, _) => "No listening they share this month",
    }
}

/// A streak as it is said in a sentence: "12-day streak".
pub(crate) fn streak_said(n: u32) -> String {
    format!("{}-day streak", thousands(n as u64))
}

/// The month's figures in a row of tiles, then the tops (`own`: one's own card;
/// `switch`: with the span picked beside the figures' heading, see `show_own`). What
/// was clicked, if anything.
fn figures_and_tops(ui: &mut Ui, card: &Card, own: bool, switch: bool) -> Option<Did> {
    let p = pal();
    let mut did = None;
    let empty = card.is_empty() || *card == (Card { since: card.since, ..Card { span: card.span, today: card.today, rich: card.rich.clone(), ..Default::default() } });
    // (The span's heading is there for its switch too, whatever the card shows: an
    // empty month is left for all time by it.)
    if switch || (!empty && (card.hours.is_some() || card.plays.is_some())) {
        // (Beside the switch, a line as tall as it: see `label_in`.)
        let line = if switch { label_in(ui, card.span.label(), SWITCH_ABOVE, SWITCH_TALL, SWITCH_UNDER) } else { label(ui, card.span.label()) };
        if switch && let Some(span) = span_switch(ui, line, card.span) {
            did = Some(Did::Span(span));
        }
    }
    if empty {
        ui.add_space(if switch { 0.0 } else { 16.0 - HEADER_GAP });
        note(ui, "\u{f001}", "Nothing to show yet", empty_note(card.span, own), None);
        return did;
    }
    // (Each with what it says in words, on hover: "1,101-day streak".)
    let mut figures: Vec<(&str, &str, String, String)> = Vec::new();
    if let Some(h) = card.hours {
        figures.push(("\u{f017}", "Listened", hours(h), format!("{} listened", hours(h))));
    }
    if let Some(n) = card.plays {
        figures.push(("\u{f001}", if n == 1 { "Play" } else { "Plays" }, thousands(n), if n == 1 { "1 play".to_owned() } else { format!("{} plays", thousands(n)) }));
    }
    // (The days as the figure, under "Streak": "1101 days" was cut to "1101 d…", then
    // "Day streak" over them to "Day stre…" in a row of three.)
    if let Some(n) = card.streak {
        figures.push(("\u{f06d}", "Streak", format!("{} d", thousands(n as u64)), streak_said(n)));
    }
    if !figures.is_empty() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let gap = 8.0;
        let w = (row.width() - gap * (figures.len() - 1) as f32) / figures.len() as f32;
        for (i, (icon, label, value, said)) in figures.iter().enumerate() {
            let tile = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, row.height()));
            ui.interact(tile, ui.scope_id().with(("card-figure", i)), Sense::hover()).on_hover_text(said);
            ui.painter().rect_filled(tile, 10.0, p.hover.gamma_multiply(0.55));
            let inner = tile.shrink2(vec2(10.0, 9.0));
            icon_at(ui, pos2(inner.left() + 5.0, inner.top() + 6.0), icon, 10.5, p.accent);
            text_in(ui, Rect::from_min_max(pos2(inner.left() + 15.0, inner.top() - 1.0), pos2(inner.right(), inner.top() + 13.0)), label, 11.0, p.dim);
            // (Smaller as it takes to be whole: a figure is never cut.)
            let value_at = Rect::from_min_max(pos2(inner.left(), inner.top() + 16.0), inner.max);
            font_in(ui, value_at, value, FontId::new(fit_size(ui, value, 16.0, 11.0, value_at.width()), theme::bold()), p.text);
        }
    }
    // What one's own card tells besides (see `Rich`): its best and its round counts,
    // then when in the day they listen.
    let r = &card.rich;
    let reached = reached_said(r);
    if !reached.is_empty() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        text_in(ui, row.with_min_y(row.top() + 6.0), &reached, 11.5, p.dim);
    }
    if let Some(rhythm) = &r.rhythm {
        label(ui, "Listening rhythm");
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let words = row.with_max_x(row.left() + (row.width() * 0.42).min(140.0));
        font_in(ui, words.with_max_y(row.center().y), rhythm.who.name(), FontId::new(14.0, theme::bold()), p.text);
        text_in(ui, words.with_min_y(row.center().y + 2.0), &peak_said(rhythm.peak), 11.5, p.dim);
        hour_bars(ui, Rect::from_min_max(pos2(words.right() + 10.0, row.top() + 4.0), row.max - vec2(0.0, 2.0)), &rhythm.hours, rhythm.peak, p.accent, p.dim.gamma_multiply(0.45));
    }
    if !card.artists.is_empty() {
        label(ui, "Top artists");
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 0.0), Sense::hover());
        // (A third of the row each, its face in the middle of it and its name under: one
        // too long for its third on two lines, not cut.)
        let gap = 10.0;
        let third = ((row.width() - 2.0 * gap) / 3.0).floor();
        let side = third.min(84.0);
        let font = FontId::proportional(12.5);
        let names: Vec<_> = card.artists.iter().take(3).map(|a| {
            let mut job = egui::text::LayoutJob::simple(a.name.clone(), font.clone(), p.text, third);
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            job.wrap.overflow_character = Some('\u{2026}');
            ui.painter().layout_job(job)
        }).collect();
        let tall = names.iter().map(|g| g.size().y).fold(18.0, f32::max);
        let (area, _) = ui.allocate_exact_size(vec2(row.width(), side + 4.0 + tall), Sense::hover());
        for (i, (a, galley)) in card.artists.iter().take(3).zip(names).enumerate() {
            let cell = Rect::from_min_size(area.min + vec2(i as f32 * (third + gap), 0.0), vec2(third, area.height()));
            let resp = ui.interact(cell, ui.scope_id().with(("card-artist", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&a.name);
            let art = Rect::from_center_size(pos2(cell.center().x, cell.top() + side / 2.0), vec2(side, side)).shrink(if resp.hovered() { 0.0 } else { 2.0 });
            cover(ui, art, a.art.as_deref(), side / 2.0, &a.name, Kind::Artist);
            rank(ui, art.left_top() + vec2(side * 0.15, side * 0.15), i);
            // (Centred: a galley laid out centred is drawn from its middle.)
            ui.painter().galley(pos2(cell.center().x, cell.top() + side + 4.0), galley, p.text);
            if resp.clicked() {
                did = Some(Did::Go(artist_nav(&a.name)));
            }
        }
    }
    if !card.songs.is_empty() {
        label(ui, "Top songs");
        for (i, s) in card.songs.iter().take(3).enumerate() {
            if line(ui, s, Some(i), Kind::Album, SONG) {
                did = Some(Did::Play(song_of(s)));
            }
        }
    }
    // (The album's and the playlist's covers as wide as a song's place and cover, so
    // every name down the card starts on one line: see `FEATURED`.)
    if let Some(album) = &card.album {
        label(ui, "Top album");
        if line(ui, album, None, Kind::Album, FEATURED) {
            did = Some(Did::Album(album.by.clone(), album.name.clone()));
        }
    }
    if let Some(list) = &card.list {
        label(ui, "Showcased playlist");
        let shown = Pick { by: if list.by.is_empty() { "Playlist".to_owned() } else { list.by.clone() }, ..list.clone() };
        if line(ui, &shown, None, Kind::Playlist, FEATURED) {
            did = Some(Did::Go(Nav::Search(list.name.clone())));
        }
    }
    // The song on repeat and the find, then where it was played from and its sound.
    if let Some((song, times, day)) = &r.on_repeat {
        label(ui, "On repeat");
        if line(ui, &Pick { by: with_by(&song.by, &repeat_said(*times, *day, card.today)), ..song.clone() }, None, Kind::Album, FEATURED) {
            did = Some(Did::Play(song_of(song)));
        }
    }
    if let Some((song, new)) = &r.find {
        label(ui, "Top find");
        if line(ui, &Pick { by: with_by(&song.by, &find_said(*new)), ..song.clone() }, None, Kind::Album, FEATURED) {
            did = Some(Did::Play(song_of(song)));
        }
    }
    if !r.sources.is_empty() {
        label(ui, "Played from");
        // (Its words wrap rather than cut: every share is said whole.)
        let words = ui.painter().layout(sources_said(&r.sources), FontId::proportional(12.0), p.text, ui.available_width());
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0 + words.size().y), Sense::hover());
        share_bar(ui, row.with_max_y(row.top() + 6.0), &r.sources, &part_colours(&p));
        ui.painter().galley(pos2(row.left(), row.top() + 12.0), words, p.text);
    }
    if !r.dna.is_empty() {
        label(ui, "Your sound");
        for (i, (family, pct)) in r.dna.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            sound_row(ui, row, family, *pct, part_colours(&p)[i % 3], FontId::proportional(12.0), p.text, p.dim);
        }
        if !r.styles.is_empty() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
            text_in(ui, row, &r.styles.join(" \u{b7} "), 11.5, p.dim);
        }
    }
    did
}

/// "41-day best streak · 1,000 plays · 100 hours": what was reached, in a line.
fn reached_said(r: &Rich) -> String {
    let mut said: Vec<String> = r.best_streak.map(|n| format!("{}-day best streak", thousands(n as u64))).into_iter().collect();
    said.extend(r.milestones.iter().cloned());
    said.join(" \u{b7} ")
}

/// "Peak 23:00", or "Peak 11 PM" where this PC says its times so.
pub(crate) fn peak_said(hour: usize) -> String {
    format!("Peak {}", crate::stats::hour_name(hour, false))
}

/// "9\u{d7} on Dec 4": how often a song was played on its day.
pub(crate) fn repeat_said(times: u32, day: i64, today: i64) -> String {
    format!("{times}\u{d7} on {}", crate::stats::short_day(day, today.max(day)))
}

/// "first heard here, of 23 new": the find, among the songs first heard in the span.
pub(crate) fn find_said(new: u32) -> String {
    if new <= 1 { "first heard here".to_owned() } else { format!("best of {} new songs", thousands(new as u64)) }
}

/// Who a song is by, and then what is said of it: "Ana \u{b7} 9\u{d7} on Dec 4".
fn with_by(by: &str, what: &str) -> String {
    if by.is_empty() { what.to_owned() } else { format!("{by} \u{b7} {what}") }
}

/// The colours of the parts of a share (`share_bar`) and of the sound's bars, in turn.
pub(crate) fn part_colours(p: &theme::Palette) -> [egui::Color32; 3] {
    [p.accent, p.accent2, p.dim]
}

/// The 24 hours of a day as bars across `rect`, each as tall as its plays, the peak's
/// in `lit` and the rest in `quiet`; never less than a sliver, so the day reads whole.
pub(crate) fn hour_bars(ui: &Ui, rect: Rect, hours: &[u32; 24], peak: usize, lit: egui::Color32, quiet: egui::Color32) {
    let most = hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    let gap = (rect.width() / 24.0 * 0.28).max(1.0);
    let w = ((rect.width() - gap * 23.0) / 24.0).max(1.0);
    for (h, n) in hours.iter().enumerate() {
        let tall = (*n as f32 / most * rect.height()).max(2.0);
        let bar = Rect::from_min_max(pos2(rect.left() + h as f32 * (w + gap), rect.bottom() - tall), pos2(rect.left() + h as f32 * (w + gap) + w, rect.bottom()));
        ui.painter().rect_filled(bar, (w / 2.0).min(2.0), if h == peak { lit } else { quiet });
    }
}

/// Shares (percents) side by side across `rect`, each in its colour of `colours`.
pub(crate) fn share_bar(ui: &Ui, rect: Rect, parts: &[(&str, u8)], colours: &[egui::Color32; 3]) {
    let total: f32 = parts.iter().map(|(_, p)| *p as f32).sum::<f32>().max(1.0);
    ui.painter().rect_filled(rect, rect.height() / 2.0, pal().hover);
    let mut left = rect.left();
    for (i, (_, pct)) in parts.iter().enumerate() {
        let w = rect.width() * *pct as f32 / total;
        let part = Rect::from_min_max(pos2(left, rect.top()), pos2((left + w - 1.5).max(left + 1.0), rect.bottom()));
        ui.painter().rect_filled(part, rect.height() / 2.0, colours[i % colours.len()]);
        left += w;
    }
}

/// One family of sound in `row`: its name, a bar as long as its share, its percent.
pub(crate) fn sound_row(ui: &Ui, row: Rect, family: &str, pct: u8, colour: egui::Color32, font: FontId, ink: egui::Color32, quiet: egui::Color32) {
    let name_w = (row.width() * 0.34).min(font.size * 9.0);
    let pct_w = font.size * 3.2;
    crate::views::line_in(ui, row.with_max_x(row.left() + name_w), family, font.clone(), ink);
    let track = Rect::from_center_size(pos2((row.left() + name_w + 8.0 + row.right() - pct_w) / 2.0, row.center().y), vec2((row.width() - name_w - pct_w - 8.0).max(10.0), (font.size * 0.5).max(5.0)));
    ui.painter().rect_filled(track, track.height() / 2.0, pal().hover);
    let fill = Rect::from_min_size(track.min, vec2((track.width() * pct as f32 / 100.0).max(track.height()), track.height()));
    ui.painter().rect_filled(fill, track.height() / 2.0, colour);
    ui.painter().text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, format!("{pct}%"), font, quiet);
}

/// The size, from `size` down to `least`, that `text` in the bold face fits `room` at.
fn fit_size(ui: &Ui, text: &str, size: f32, least: f32, room: f32) -> f32 {
    let wide = |size: f32| ui.painter().layout_no_wrap(text.to_owned(), FontId::new(size, theme::bold()), pal().text).size().x;
    let mut at = size;
    while at > least && wide(at) > room {
        at -= 0.5;
    }
    at
}

/// How wide a song's place is, before its cover (see `line`).
const RANK: f32 = 18.0;

/// A song's cover's side.
const SONG: f32 = 36.0;

/// The album's and the playlist's covers' side: a song's place and its cover together,
/// so their names start where the songs' do.
const FEATURED: f32 = RANK + SONG;

/// The room over a heading (what sets a part of the card off from the one above it),
/// and the room kept clear under its line before what it is over.
const LABEL_ABOVE: f32 = 12.0;
const LABEL_UNDER: f32 = 6.0;

/// How tall the span's switch is (its track: see `span_switch`), and the room over
/// and under the line it is on, one's own card's first heading: 8 points clear over
/// it, from the hairline under the name's part of the card (2 points over the line's
/// room), and 8 under it before the figures' tiles (a heading's room and 2 more). No
/// more over it than that: a card with all it can hold is whole in a window 720 high.
const SWITCH_TALL: f32 = 22.0;
const SWITCH_ABOVE: f32 = 6.0;
const SWITCH_UNDER: f32 = LABEL_UNDER + 2.0;

/// A small heading over a part of the card, with room above it and under it. Where its
/// line is.
fn label(ui: &mut Ui, text: &str) -> Rect {
    label_in(ui, text, LABEL_ABOVE, 0.0, LABEL_UNDER)
}

/// `label`, with `above` over its line, the line `least` high at least and `under`
/// kept clear under it: the figures' heading on one's own card, whose line is as tall
/// as the span's switch beside it (taller than its words: centred on a line only as
/// tall as them, the switch hung under it, 3 points off the tiles).
fn label_in(ui: &mut Ui, text: &str, above: f32, least: f32, under: f32) -> Rect {
    let font = FontId::new(12.0, theme::bold());
    let tall = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), pal().dim).size().y.max(least);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), above + tall + under), Sense::hover());
    let line = Rect::from_min_max(pos2(rect.left(), rect.top() + above), pos2(rect.right(), rect.bottom() - under));
    font_in(ui, line, text, font, pal().dim);
    line
}

/// On one's own card, at the right of the figures' heading (`line`): the span the card
/// covers, the two side by side on one small track, the one picked quietly filled
/// (the accent is the picture's button's alone). The other, when it is clicked.
fn span_switch(ui: &mut Ui, line: Rect, span: Span) -> Option<Span> {
    let p = pal();
    let font = FontId::proportional(11.0);
    let inset = 2.0;
    let tall = SWITCH_TALL - 2.0 * inset;
    let spans = Span::ALL;
    let wide = spans.map(|s| ui.painter().layout_no_wrap(s.short().to_owned(), font.clone(), p.text).size().x + 16.0);
    let track = Rect::from_min_max(pos2(line.right() - wide.iter().sum::<f32>() - 2.0 * inset, line.center().y - tall / 2.0 - inset), pos2(line.right(), line.center().y + tall / 2.0 + inset));
    ui.painter().rect_filled(track, track.height() / 2.0, p.hover.gamma_multiply(0.55));
    let mut picked = None;
    let mut left = track.left() + inset;
    for (s, wide) in spans.into_iter().zip(wide) {
        let cell = Rect::from_min_size(pos2(left, track.top() + inset), vec2(wide, tall));
        left += wide;
        let on = s == span;
        let resp = ui.interact(cell, ui.scope_id().with(("card-span", s.short())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(match s {
            Span::Week => "This week, from Monday",
            Span::Month => "The last 30 days",
            Span::Year => "This year, from January 1",
            Span::AllTime => "All your listening",
        });
        if on {
            ui.painter().rect_filled(cell, tall / 2.0, p.text.gamma_multiply(0.12));
        }
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, s.short(), font.clone(), if on || resp.hovered() { p.text } else { p.dim });
        if resp.clicked() && !on {
            picked = Some(s);
        }
    }
    picked
}

/// A place in a top three, on a disc at a cover's corner (as the Stats page's tiles have).
fn rank(ui: &Ui, at: egui::Pos2, i: usize) {
    let p = pal();
    ui.painter().circle_filled(at, 9.5, p.bg.gamma_multiply(0.92));
    ui.painter().text(at, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(10.5), p.text);
}

/// Where an artist on a card leads: their own page, found by name (the card has no id
/// for them; see `crate::promoted`), or a search for the name when nobody is found:
/// a card names channels, SoundCloud profiles and files' artists too (`crate::OR_SEARCH`).
pub(crate) fn artist_nav(name: &str) -> Nav {
    Nav::Artist(crate::ArtistRef::ByName(crate::api::Card { name: name.to_owned(), sub: crate::OR_SEARCH.into(), ..Default::default() }))
}

/// A song on a card, to play: the card says only its title, artist and cover, so it is
/// a song known by its name (see `resolve::named_uri`), matched as it plays.
pub(crate) fn song_of(pick: &Pick) -> crate::api::Track {
    crate::api::Track { uri: crate::resolve::named_uri(&pick.by, &pick.name), name: pick.name.clone(), artists: pick.by.clone(), art: pick.art.clone(), art_big: pick.art.clone(), ..Default::default() }
}

/// A click on a card's song plays it and one on its album opens the album, as on the
/// Stats page: neither is a search for its name.
#[cfg(test)]
#[test]
fn a_song_on_a_stats_card_plays_and_its_album_opens() {
    let pick = Pick { name: "One More Time".into(), by: "Daft Punk".into(), art: Some("https://i.scdn.co/image/x".into()) };
    let t = song_of(&pick);
    assert!(crate::resolve::is_named(&t.uri) && t.uri == crate::resolve::named_uri("Daft Punk", "One More Time"));
    assert!(t.name == "One More Time" && t.artists == "Daft Punk" && t.art == pick.art && !t.unloaded());
    let src = include_str!("stats_card.rs");
    let code = &src[..src.find("pub(crate) fn artist_nav").unwrap()];
    assert!(code.contains("did = Some(Did::Play(song_of(s)));") && code.contains("did = Some(Did::Album(album.by.clone(), album.name.clone()));"));
    assert_eq!(code.matches("Nav::Search(").count(), 1, "only the showcased playlist is searched for");
}

#[cfg(test)]
#[test]
fn an_artist_on_a_stats_card_opens_their_page_by_name() {
    assert!(matches!(artist_nav("Tyler, The Creator"), Nav::Artist(c) if c.id.is_empty() && c.name == "Tyler, The Creator" && c.sub == crate::OR_SEARCH));
}

/// One row: its place (`rank`), a cover `side` high, the name and who it is by. True
/// when clicked.
fn line(ui: &mut Ui, pick: &Pick, rank: Option<usize>, kind: Kind, side: f32) -> bool {
    let p = pal();
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), side + 6.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(row.expand2(vec2(6.0, 0.0)), 6.0, p.text.gamma_multiply(0.05));
    }
    let mut left = row.left();
    if let Some(i) = rank {
        ui.painter().text(pos2(left + 6.0, row.center().y), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(12.0), p.dim);
        left += RANK;
    }
    let art = Rect::from_min_size(pos2(left, row.center().y - side / 2.0), vec2(side, side));
    cover(ui, art, pick.art.as_deref(), 6.0, &pick.name, kind);
    let words = Rect::from_min_max(pos2(art.right() + 10.0, art.top()), pos2(row.right(), art.bottom()));
    // (Beside a taller cover, its two lines as close as a song's, in its middle.)
    let words = Rect::from_center_size(words.center(), vec2(words.width(), words.height().min(SONG)));
    if pick.by.is_empty() {
        text_in(ui, words, &pick.name, 13.5, p.text);
    } else {
        text_in(ui, words.with_max_y(words.center().y + 1.0), &pick.name, 13.5, p.text);
        text_in(ui, words.with_min_y(words.center().y + 1.0), &pick.by, 11.5, p.dim);
    }
    resp.clicked()
}

// ---- One's own card: its picture, at its foot ----

/// What is said at one's own card's foot when it isn't shared in parties.
const ONLY_YOU: &str = "Only you see it: you don't share your stats in parties (Settings).";

/// The room over the foot's hairline, and under it before its buttons.
const FOOT_GAP: f32 = 10.0;

/// How tall one's own card's foot is (see `footer`), in the room `ui` has.
fn footer_tall(ui: &Ui, tools: &Tools) -> f32 {
    let note = if tools.shared { 0.0 } else { 6.0 + ui.painter().layout(ONLY_YOU.to_owned(), FontId::proportional(11.5), pal().dim, ui.available_width()).size().y };
    FOOT_GAP + 1.0 + FOOT_GAP + 28.0 + note
}

/// One's own card's foot: under a hairline from edge to edge of the card (`edge`), its
/// picture copied (the card's one button in the accent) or saved, and under them the
/// word that only they see it, when the card isn't shared in parties. What was
/// pressed, if anything.
fn footer(ui: &mut Ui, tools: &Tools, edge: egui::Rangef, who: &Who, card: &Card) -> Option<Did> {
    use crate::poster::Want;
    let p = pal();
    let mut did = None;
    ui.add_space(FOOT_GAP);
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(edge, rule.center().y, Stroke::new(1.0, p.border));
    ui.add_space(FOOT_GAP);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let busy = tools.making.is_some();
        let copy = match (tools.making, tools.copied) {
            (Some(Want::Copy), _) => "Copying\u{2026}",
            (_, true) => "Copied!",
            _ => "Copy PNG",
        };
        let save = if tools.making == Some(Want::Save) { "Saving\u{2026}" } else { "Save PNG" };
        if crate::views::pill_enabled(ui, copy, true, !busy, "Copy your stats card as a picture, to paste to friends", "Making the picture\u{2026}").clicked() {
            did = Some(Did::Picture(Want::Copy));
        }
        if crate::views::pill_enabled(ui, save, false, !busy, "Save your stats card as a PNG file", "Making the picture\u{2026}").clicked() {
            did = Some(Did::Picture(Want::Save));
        }
        if crate::views::pill_enabled(ui, "Share link", false, !busy, "Share your card as a page with a link of its own: you see all it shows first", "Making the picture\u{2026}").clicked() {
            did = Some(Did::ShareLink);
        }
        // The shape and the colours the picture is made in, in a menu of its own at
        // the row's end (on a line of their own, the card was no longer whole in a
        // window 720 high).
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let hint = format!("The picture's shape and colours: {}, {}", tools.made.format.label(), tools.made.skin.label());
            let more = crate::views::pill_enabled(ui, "\u{f1de}", false, !busy, &hint, "Making the picture\u{2026}");
            // It stays open as one is picked, and shows the picture as it would be
            // made beside them: the card keeps the window's colours and its own
            // shape, so nothing else showed that a pick had done anything.
            egui::Popup::menu(&more).id(picture_menu()).gap(6.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        ui.set_width(PICKS);
                        ui.label(egui::RichText::new("Shape").size(11.5).color(p.dim));
                        for f in crate::poster::Format::ALL {
                            if ui.selectable_label(tools.made.format == f, f.label()).clicked() && tools.made.format != f {
                                did = Some(Did::Format(f));
                            }
                        }
                        ui.separator();
                        ui.label(egui::RichText::new("Colours").size(11.5).color(p.dim));
                        let skins = std::iter::once(crate::poster::Skin::Now).chain(crate::poster::SKINS.iter().map(|n| crate::poster::Skin::Theme(n))).chain(tools.album.clone().map(crate::poster::Skin::Album));
                        for skin in skins {
                            if ui.selectable_label(tools.made.skin == skin, skin.label()).clicked() && tools.made.skin != skin {
                                did = Some(Did::Skin(skin));
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.set_width(crate::poster::SMALL.x);
                        small_picture(ui, who, card, &tools.made);
                    });
                });
            });
        });
    });
    if !tools.shared {
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new(ONLY_YOU).size(11.5).color(p.dim)).wrap());
    }
    did
}

/// How wide the picks are in the picture's menu, beside its small picture.
const PICKS: f32 = 150.0;

/// What the picture's menu says under its small picture when a skin's colours
/// couldn't be had (an album's cover that can't be read): Copy and Save make it in the
/// window's colours then, and so is the small picture.
const PLAIN: &str = "No cover to read: the app's colours";

/// What tells the small picture of this card from any other's, and from its own over
/// another span or once more is played: whose it is and all it shows. The face by its
/// bytes, not where they are kept: another picture may come to be kept there.
fn stamp(who: &Who, card: &Card) -> u64 {
    crate::hash::fnv1a64(format!("{}\u{0}{:?}\u{0}{card:?}", who.name, who.pic.map(|b| crate::hash::fnv1a64(b.iter().copied()))).bytes())
}

/// In the picture's menu: the picture as Copy and Save would make it now (`made`: its
/// shape and colours), small, in the room a story's takes, and how large it is made
/// under it. (The same picture, shrunk: see `poster::small`.)
fn small_picture(ui: &mut Ui, who: &Who, card: &Card, made: &crate::poster::Made) {
    let p = pal();
    let small = crate::poster::small(ui.ctx(), stamp(who, card), made, || picture_as(who.name.to_owned(), who.pic.cloned(), card.clone(), made.format));
    ui.label(egui::RichText::new("The picture").size(11.5).color(p.dim));
    ui.add_space(4.0);
    let room = crate::poster::SMALL;
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    // (The card itself is as tall as it is: known once it is laid out.)
    let shape = small.pixels.or(made.format.pixels()).map_or(vec2(4.0, 5.0), |[w, h]| vec2(w as f32, h as f32));
    let size = shape * (room.x / shape.x).min(room.y / shape.y);
    let at = Rect::from_min_size(pos2(rect.center().x - size.x / 2.0, rect.top()), size);
    match &small.texture {
        Some(texture) => {
            ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
            ui.painter().rect_stroke(at, 0.0, Stroke::new(1.0, p.border), egui::StrokeKind::Outside);
        }
        None => {
            ui.painter().rect(at, 4.0, p.hover, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            if small.failed {
                ui.painter().text(at.center(), Align2::CENTER_CENTER, "Couldn't be drawn", FontId::proportional(11.5), p.dim);
            } else {
                egui::Spinner::new().size(18.0).color(p.dim).paint_at(ui, Rect::from_center_size(at.center(), vec2(18.0, 18.0)));
            }
        }
    }
    ui.add_space(4.0);
    let says = match small.pixels {
        Some([w, h]) => format!("{w} \u{d7} {h}"),
        None => "\u{2026}".to_owned(),
    };
    ui.label(egui::RichText::new(says).size(11.5).color(p.dim));
    if small.plain && small.texture.is_some() {
        ui.add(egui::Label::new(egui::RichText::new(PLAIN).size(11.5).color(p.dim)).wrap());
    }
}

/// The card as a picture (see `poster`), `poster::CARD` points wide: the same card,
/// laid out for a picture passed around. Its owner's face large over a wash of their
/// covers, the span's figures large with their digits lined up, their top artist in
/// the spotlight beside the songs and the album, and the noobify.xyz at its foot.
pub fn picture(name: String, pic: Option<std::sync::Arc<Vec<u8>>>, card: Card) -> crate::poster::Draw {
    Box::new(move |ui: &mut Ui| poster(ui, &name, pic.as_ref(), &card))
}

/// The card as a picture in `format`: the card itself, or laid out afresh to fill a
/// shape of a fixed size (see `poster_fixed`).
pub fn picture_as(name: String, pic: Option<std::sync::Arc<Vec<u8>>>, card: Card, format: crate::poster::Format) -> crate::poster::Draw {
    match format {
        crate::poster::Format::Card => picture(name, pic, card),
        _ => Box::new(move |ui: &mut Ui| poster_fixed(ui, &name, pic.as_ref(), &card, format)),
    }
}

/// A part of a picture of a fixed size: how tall it is, how much it is wanted (the
/// least wanted are left out first when not all fit: a part is left out whole, never
/// cut), and how it is drawn in the room it is given.
struct Part<'a> {
    tall: f32,
    keep: u8,
    draw: Box<dyn Fn(&Ui, Rect) + 'a>,
}

/// Where each of `parts` goes down a column `room` tall, in their order, with `gap`
/// between them at least: the least wanted left out until the rest fit, and what room
/// is left over shared out between them (up to `gap` again). Each kept part with its
/// top, from the column's.
fn placed(mut parts: Vec<Part<'_>>, room: f32, gap: f32) -> Vec<(Part<'_>, f32)> {
    let need = |parts: &[Part]| parts.iter().map(|p| p.tall).sum::<f32>() + gap * parts.len().saturating_sub(1) as f32;
    while need(&parts) > room && !parts.is_empty() {
        // (Of those least wanted, the last.)
        let least = parts.iter().map(|p| p.keep).min().unwrap_or(0);
        let at = parts.iter().rposition(|p| p.keep == least).expect("one");
        parts.remove(at);
    }
    let spare = (room - need(&parts)).max(0.0);
    let more = if parts.len() > 1 { (spare / (parts.len() - 1) as f32).min(gap) } else { 0.0 };
    let mut top = 0.0;
    parts
        .into_iter()
        .map(|p| {
            let at = top;
            top += p.tall + gap + more;
            (p, at)
        })
        .collect()
}

/// The card laid out afresh for a picture of a fixed size (`format`), filling the room
/// `ui` has: its owner and its title large, then its figures, its rhythm, its tops,
/// where it was played from and its sound, as many as fit (see `placed`); a wide one in
/// two columns. No word on it is smaller than a phone reads (`Format::least_text`).
fn poster_fixed(ui: &mut Ui, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>, card: &Card, format: crate::poster::Format) {
    use crate::poster::{Format, MIN_CONTRAST, figure_in, inks, readable};
    use crate::views::line_in;
    let p = pal();
    let bg = p.bg.to_opaque();
    let [ink, quiet] = inks();
    let accent = crate::poster::accent_ink();
    let accent2 = readable(p.accent2, bg, MIN_CONTRAST);
    let whole = ui.max_rect();
    // (Every size of words on it, from the least a phone reads.)
    let k = format.least_text() / 15.0;
    let font = |size: f32| FontId::proportional(size * k);
    let bold = |size: f32| FontId::new(size * k, theme::bold());
    let pad = 28.0 * k.min(1.2);
    let back = ui.painter().add(egui::Shape::Noop);
    let inner = whole.shrink(pad);
    let foot = 22.0 * k;
    let gap = 14.0 * k;
    let wide = format == Format::Wide;
    let empty = card.is_empty() || *card == (Card { since: card.since, ..Card { span: card.span, today: card.today, rich: card.rich.clone(), ..Default::default() } });
    let r = &card.rich;
    let colours = [accent, accent2, quiet];
    // A small heading over a part, and the room under it.
    let head_tall = 26.0 * k;
    let heading = move |ui: &Ui, rect: Rect, text: &str| {
        line_in(ui, rect.with_max_y(rect.top() + 18.0 * k), text, bold(15.0), quiet);
    };

    // Whose card, and its title.
    let owner = Part {
        tall: 76.0 * k,
        keep: 10,
        draw: Box::new(move |ui, rect| {
            let side = rect.height().min(76.0 * k);
            let mark = Rect::from_min_size(pos2(rect.left(), rect.center().y - side / 2.0), vec2(side, side));
            ui.painter().circle_stroke(mark.center(), side / 2.0 + 1.5, Stroke::new(2.0, accent));
            face(ui, mark, name, pic);
            let words = Rect::from_min_max(pos2(mark.right() + 16.0, rect.top()), rect.max);
            let size = fit_size(ui, name, 30.0 * k, format.least_text().max(20.0 * k), words.width());
            line_in(ui, words.with_max_y(rect.center().y + 4.0), name, FontId::new(size, theme::bold()), ink);
            // ("Since September 2024" where the whole of it has no room: never cut.)
            let since = match card.since.map(month_name) {
                Some(month) => {
                    let long = format!("Listening since {month}");
                    if ui.painter().layout_no_wrap(long.clone(), font(16.0), quiet).size().x <= words.width() { long } else { format!("Since {month}") }
                }
                None => "Listening stats".to_owned(),
            };
            line_in(ui, words.with_min_y(rect.center().y + 6.0), &since, font(16.0), quiet);
        }),
    };
    let title = card.title();
    let titled = Part {
        tall: 54.0 * k,
        keep: 10,
        draw: Box::new(move |ui, rect| {
            let size = fit_size(ui, &title, 42.0 * k, 22.0 * k, rect.width());
            line_in(ui, rect, &title, FontId::new(size, theme::bold()), accent);
        }),
    };
    let mut parts: Vec<Part> = Vec::new();
    let mut right: Vec<Part> = Vec::new();
    parts.push(owner);
    parts.push(titled);
    if empty {
        parts.push(Part {
            tall: 110.0 * k,
            keep: 9,
            draw: Box::new(move |ui, rect| {
                ui.painter().rect_filled(rect, 14.0, p.hover.gamma_multiply(0.55));
                ui.painter().text(rect.center() - vec2(0.0, 14.0 * k), Align2::CENTER_CENTER, "Nothing to show yet", bold(20.0), ink);
                ui.painter().text(rect.center() + vec2(0.0, 16.0 * k), Align2::CENTER_CENTER, empty_note(card.span, true), font(15.0), quiet);
            }),
        });
    }
    // The figures, large.
    let mut figures: Vec<(String, &'static str)> = Vec::new();
    if let Some(h) = card.hours {
        figures.push((hours_figure(h), "hours"));
    }
    if let Some(n) = card.plays {
        figures.push((thousands(n), if n == 1 { "play" } else { "plays" }));
    }
    if let Some(n) = card.streak {
        figures.push((thousands(n as u64), "day streak"));
    }
    if !figures.is_empty() && wide {
        // (Wide, one under another, each its figure and what it counts on one line: a
        // row of three tiles leaves "day streak" no room at a size a phone reads.)
        let n = figures.len();
        parts.push(Part {
            tall: n as f32 * 40.0 * k,
            keep: 9,
            draw: Box::new(move |ui, rect| {
                for (i, (value, unit)) in figures.iter().enumerate() {
                    let row = Rect::from_min_size(pos2(rect.left(), rect.top() + i as f32 * 40.0 * k), vec2(rect.width(), 40.0 * k));
                    let drawn = figure_in(ui, pos2(row.left(), row.center().y), Align2::LEFT_CENTER, value, bold(28.0), ink, row.width() * 0.55);
                    line_in(ui, Rect::from_min_max(pos2(drawn.right() + 12.0, row.top()), row.max), unit, font(15.0), quiet);
                }
            }),
        });
    } else if !figures.is_empty() {
        parts.push(Part {
            tall: 88.0 * k,
            keep: 9,
            draw: Box::new(move |ui, row| {
                let gap = 10.0 * k;
                let w = (row.width() - gap * (figures.len() - 1) as f32) / figures.len() as f32;
                for (i, (value, unit)) in figures.iter().enumerate() {
                    let tile = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, row.height()));
                    ui.painter().rect_filled(tile, 14.0, p.hover.gamma_multiply(0.55));
                    let inside = tile.shrink2(vec2(14.0 * k.min(1.2), 10.0 * k));
                    figure_in(ui, pos2(inside.left(), inside.top()), Align2::LEFT_TOP, value, bold(34.0), ink, inside.width());
                    line_in(ui, inside.with_min_y(inside.bottom() - 20.0 * k), unit, font(15.0), quiet);
                }
            }),
        });
    }
    let (rhythm, sources, sound) = (r.rhythm.filter(|_| !empty), (!empty && !r.sources.is_empty()).then_some(&r.sources), (!empty && !r.dna.is_empty()).then_some(&r.dna));
    let side = if wide { &mut right } else { &mut parts };
    if let Some(rhythm) = rhythm {
        side.push(Part {
            tall: head_tall + 78.0 * k,
            keep: 7,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "Listening rhythm");
                let row = rect.with_min_y(rect.top() + head_tall);
                let words = row.with_max_x(row.left() + (row.width() * 0.5).min(280.0 * k));
                // ("Round the Clock" whole, smaller if it must be, never cut.)
                let size = fit_size(ui, rhythm.who.name(), 24.0 * k, format.least_text(), words.width());
                line_in(ui, words.with_max_y(row.center().y + 2.0), rhythm.who.name(), FontId::new(size, theme::bold()), ink);
                line_in(ui, words.with_min_y(row.center().y + 6.0), &peak_said(rhythm.peak), font(16.0), quiet);
                hour_bars(ui, Rect::from_min_max(pos2(words.right() + 12.0, row.top() + 4.0), row.max - vec2(0.0, 4.0)), &rhythm.hours, rhythm.peak, accent, quiet.gamma_multiply(0.45));
            }),
        });
    }
    // The tops: the top artists side by side, then the songs.
    if !card.artists.is_empty() && !wide {
        let artists = &card.artists;
        // (A post's shape has the least room down it: smaller faces, so the tops stay.)
        let face_side = if format == Format::Portrait { 92.0 } else { 118.0 } * k;
        parts.push(Part {
            // (With room under the names, clear of the line over the foot.)
            tall: head_tall + face_side + 28.0 * k + 18.0 * k,
            keep: 8,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "Top artists");
                let row = rect.with_min_y(rect.top() + head_tall);
                let shown = artists.len().min(3);
                // Each its third of the row: its face in the middle of it, its name centred
                // under its face, as wide as the third.
                let third = row.width() / 3.0;
                let side = face_side.min(third - 24.0);
                let first = row.left() + (row.width() - third * shown as f32) / 2.0;
                for (i, a) in artists.iter().take(shown).enumerate() {
                    let middle = first + third * (i as f32 + 0.5);
                    let art = Rect::from_center_size(pos2(middle, row.top() + side / 2.0), vec2(side, side));
                    cover(ui, art, a.art.as_deref(), side / 2.0, &a.name, Kind::Artist);
                    let font = if i == 0 { bold(17.0) } else { font(16.0) };
                    let room = third - 8.0;
                    let wide = ui.painter().layout_no_wrap(a.name.clone(), font.clone(), ink).size().x.min(room);
                    line_in(ui, Rect::from_center_size(pos2(middle, art.bottom() + 16.0 * k), vec2(wide, 24.0 * k)), &a.name, font, ink);
                }
            }),
        });
    }
    if !card.songs.is_empty() {
        let songs = &card.songs;
        // (Two beside a wide one's rhythm: three leave them no room. Each with room for its
        // title on two lines, where one has no room for the whole of it.)
        let n = songs.len().min(if wide { 2 } else { 3 });
        // (Wide: the right column's width less a cover, see the columns below.)
        let title_room = (inner.width() - 2.0 * gap) * WIDE_RIGHT - 44.0 * k - 12.0;
        let two = wide && songs.iter().take(n).any(|s| ui.painter().layout_no_wrap(s.name.clone(), bold(17.0), ink).size().x > title_room);
        let row_tall = if two { 64.0 } else { 52.0 } * k;
        let side = if wide { &mut right } else { &mut parts };
        side.push(Part {
            tall: head_tall + n as f32 * row_tall,
            keep: 6,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "Top songs");
                for (i, s) in songs.iter().take(n).enumerate() {
                    let row = Rect::from_min_size(pos2(rect.left(), rect.top() + head_tall + i as f32 * row_tall), vec2(rect.width(), row_tall));
                    let art = Rect::from_min_size(pos2(row.left(), row.center().y - 22.0 * k), vec2(44.0 * k, 44.0 * k));
                    cover(ui, art, s.art.as_deref(), 8.0, &s.name, Kind::Album);
                    let words = Rect::from_min_max(pos2(art.right() + 12.0, art.top()), pos2(row.right(), art.bottom()));
                    let one = ui.painter().layout_no_wrap(s.name.clone(), bold(17.0), ink).size().x <= words.width();
                    if one || !wide {
                        line_in(ui, words.with_max_y(words.center().y + 1.0), &s.name, bold(17.0), ink);
                        line_in(ui, words.with_min_y(words.center().y + 3.0), &s.by, font(15.0), quiet);
                    } else {
                        let title = two_lines(ui, &s.name, bold(17.0), ink, words.width());
                        let by_tall = 20.0 * k;
                        let top = row.center().y - (title.size().y + 2.0 + by_tall) / 2.0;
                        let below = top + title.size().y + 2.0;
                        ui.painter().galley(pos2(words.left(), top), title, ink);
                        line_in(ui, Rect::from_min_max(pos2(words.left(), below), pos2(words.right(), below + by_tall)), &s.by, font(15.0), quiet);
                    }
                }
            }),
        });
    }
    if let Some(shares) = sources {
        let side = if wide { &mut parts } else { &mut parts };
        let said = sources_said(shares);
        side.push(Part {
            tall: head_tall + 14.0 * k + 2.0 * 22.0 * k,
            keep: 5,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "Played from");
                let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + head_tall), vec2(rect.width(), 8.0 * k));
                share_bar(ui, bar, shares, &colours);
                let words = ui.painter().layout(said.clone(), font(16.0), ink, rect.width());
                ui.painter().galley(pos2(rect.left(), bar.bottom() + 8.0 * k), words, ink);
            }),
        });
    }
    if let Some(dna) = sound {
        let n = dna.len();
        let styles = r.styles.join(" \u{b7} ");
        let side = if wide { &mut right } else { &mut parts };
        side.push(Part {
            tall: head_tall + n as f32 * 28.0 * k + if styles.is_empty() { 0.0 } else { 24.0 * k },
            keep: 4,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "Your sound");
                for (i, (family, pct)) in dna.iter().enumerate() {
                    let row = Rect::from_min_size(pos2(rect.left(), rect.top() + head_tall + i as f32 * 28.0 * k), vec2(rect.width(), 28.0 * k));
                    sound_row(ui, row, family, *pct, colours[i % 3], font(15.0), ink, quiet);
                }
                if !styles.is_empty() {
                    line_in(ui, rect.with_min_y(rect.bottom() - 22.0 * k), &styles, font(15.0), quiet);
                }
            }),
        });
    }
    if let Some((song, times, day)) = r.on_repeat.as_ref().filter(|_| !empty) {
        let said = with_by(&song.by, &repeat_said(*times, *day, card.today));
        let side = if wide { &mut right } else { &mut parts };
        side.push(Part {
            tall: head_tall + 56.0 * k,
            keep: 3,
            draw: Box::new(move |ui, rect| {
                heading(ui, rect, "On repeat");
                let row = rect.with_min_y(rect.top() + head_tall);
                let art = Rect::from_min_size(pos2(row.left(), row.center().y - 24.0 * k), vec2(48.0 * k, 48.0 * k));
                cover(ui, art, song.art.as_deref(), 8.0, &song.name, Kind::Album);
                let words = Rect::from_min_max(pos2(art.right() + 12.0, art.top()), pos2(row.right(), art.bottom()));
                line_in(ui, words.with_max_y(words.center().y + 1.0), &song.name, bold(17.0), ink);
                line_in(ui, words.with_min_y(words.center().y + 3.0), &said, font(15.0), quiet);
            }),
        });
    }

    // Down one column, or two side by side; the foot at the bottom.
    let body = inner.with_max_y(inner.bottom() - foot - gap * 0.5);
    let columns: Vec<(Rect, Vec<Part>)> = if wide {
        // (Half each: the left has no room to give, its "Since September 2024" whole.)
        let room = body.width() - 2.0 * gap;
        vec![(body.with_max_x(body.left() + room * (1.0 - WIDE_RIGHT)), parts), (body.with_min_x(body.right() - room * WIDE_RIGHT), right)]
    } else {
        vec![(body, parts)]
    };
    for (column, parts) in columns {
        for (part, top) in placed(parts, column.height(), gap) {
            (part.draw)(ui, Rect::from_min_size(pos2(column.left(), column.top() + top), vec2(column.width(), part.tall)));
        }
    }
    let foot_at = Rect::from_min_max(pos2(inner.left(), inner.bottom() - foot), inner.max);
    ui.painter().hline(foot_at.x_range(), foot_at.top() - gap * 0.25, Stroke::new(1.0, p.border));
    let site = ui.painter().text(foot_at.right_center() + vec2(0.0, 2.0), Align2::RIGHT_CENTER, "noobify.xyz", bold(15.0), accent);
    ui.painter().circle_filled(pos2(site.left() - 8.0, site.center().y), 3.0 * k, accent);
    line_in(ui, Rect::from_min_max(pos2(foot_at.left(), foot_at.top() + 2.0), pos2(site.left() - 20.0, foot_at.bottom() + 2.0)), &format!("{name}'s listening \u{b7} {}", card.title()), font(15.0), quiet);

    // The card's background, and the wash of its covers fading down its top.
    let covers: Vec<String> = card.artists.iter().chain(&card.songs).chain(&card.album).filter_map(|a| a.art.clone()).collect();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ("stats-card", name, &covers).hash(&mut h);
        h.finish()
    };
    let wash = crate::poster::ambient_texture(ui.ctx(), key, || covers.clone());
    let hero = Rect::from_min_size(whole.min, vec2(whole.width(), (whole.height() * 0.45).min(420.0))).shrink(1.0);
    ui.painter().set(
        back,
        egui::Shape::Vec(vec![
            egui::epaint::RectShape::new(whole, CornerRadius::same(16), bg, Stroke::new(1.0, p.border), egui::StrokeKind::Inside).into(),
            crate::recap::wash(hero, 15.0, wash.as_ref().map(|t| t.id()), p.accent2.gamma_multiply(0.2)),
        ]),
    );
    ui.allocate_rect(whole, Sense::hover());
}

/// How much of a wide card's room its right column takes.
const WIDE_RIGHT: f32 = 0.5;

/// `text` laid out on at most two lines `width` wide, the second cut short only where
/// even two have no room for it.
fn two_lines(ui: &Ui, text: &str, font: FontId, colour: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, colour, width);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('\u{2026}');
    ui.painter().layout_job(job)
}

fn poster(ui: &mut Ui, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>, card: &Card) {
    use crate::poster::{figure, inks};
    use crate::views::line_in;
    let p = pal();
    let [ink, quiet] = inks();
    // (Held readable over the wash too: see `poster::wash_inks`.)
    let accent = crate::poster::accent_ink();
    let width = ui.available_width();
    let pad = 32.0;
    let back = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let at = |ui: &mut Ui, tall: f32| {
        let (row, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
        Rect::from_min_max(pos2(row.left() + pad, row.top()), pos2(row.right() - pad, row.bottom()))
    };
    at(ui, pad);

    // Whose card, and its span.
    let head = at(ui, 76.0);
    let mark = Rect::from_center_size(pos2(head.left() + 38.0, head.center().y), vec2(72.0, 72.0));
    ui.painter().circle_stroke(mark.center(), 38.5, Stroke::new(2.0, accent));
    face(ui, mark, name, pic);
    let span = card.span.label();
    let span_w = ui.painter().layout_no_wrap(span.to_owned(), FontId::new(13.0, theme::bold()), accent).size().x + 24.0;
    let tag = Rect::from_center_size(pos2(head.right() - span_w / 2.0, head.center().y - 14.0), vec2(span_w, 26.0));
    ui.painter().rect_stroke(tag, 13.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
    ui.painter().text(tag.center(), Align2::CENTER_CENTER, span, FontId::new(13.0, theme::bold()), accent);
    // The name short of the span's tag, beside it; the line under it all the way across.
    let words = Rect::from_min_max(pos2(mark.right() + 18.0, head.top()), pos2(tag.left() - 12.0, head.bottom()));
    line_in(ui, words.with_max_y(head.center().y + 4.0), name, FontId::new(30.0, theme::bold()), ink);
    let since = card.since.map(|d| format!("Listening since {}", month_name(d))).unwrap_or_else(|| "Listening stats".to_owned());
    line_in(ui, words.with_max_x(head.right()).with_min_y(head.center().y + 6.0), &since, FontId::proportional(15.0), quiet);
    at(ui, 22.0);

    let empty = card.is_empty() || *card == (Card { since: card.since, ..Card { span: card.span, today: card.today, rich: card.rich.clone(), ..Default::default() } });
    if empty {
        let well = at(ui, 120.0);
        ui.painter().rect_filled(well, 14.0, p.hover.gamma_multiply(0.55));
        // (One's own card's picture: said to them.)
        let sub = empty_note(card.span, true);
        ui.painter().text(well.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, "Nothing to show yet", FontId::new(20.0, theme::bold()), ink);
        ui.painter().text(well.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, sub, FontId::proportional(14.0), quiet);
        at(ui, 24.0);
    }

    // The figures, large.
    let mut figures: Vec<(&str, String, &str)> = Vec::new();
    if let Some(h) = card.hours {
        let (n, unit) = (hours_figure(h), "hours listened");
        figures.push(("\u{f017}", n, unit));
    }
    if let Some(n) = card.plays {
        figures.push(("\u{f001}", thousands(n), if n == 1 { "play" } else { "plays" }));
    }
    if let Some(n) = card.streak {
        // (Read as "12-day streak": see `streak_said`.)
        figures.push(("\u{f06d}", thousands(n as u64), "day streak"));
    }
    if !figures.is_empty() {
        let row = at(ui, 96.0);
        let gap = 12.0;
        let w = (row.width() - gap * (figures.len() - 1) as f32) / figures.len() as f32;
        for (i, (icon, value, unit)) in figures.iter().enumerate() {
            let tile = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, row.height()));
            ui.painter().rect_filled(tile, 14.0, p.hover.gamma_multiply(0.55));
            let inside = tile.shrink2(vec2(16.0, 14.0));
            icon_at(ui, pos2(inside.left() + 7.0, inside.top() + 8.0), icon, 14.0, accent);
            crate::poster::figure_in(ui, pos2(inside.left(), inside.top() + 20.0), Align2::LEFT_TOP, value, FontId::new(36.0, theme::bold()), ink, inside.width());
            line_in(ui, Rect::from_min_max(pos2(inside.left() + 20.0, inside.top()), pos2(inside.right(), inside.top() + 16.0)), unit, FontId::proportional(13.0), quiet);
        }
        at(ui, 24.0);
    }
    let r = &card.rich;
    if !empty {
        let reached = reached_said(r);
        if !reached.is_empty() {
            let row = at(ui, 22.0);
            line_in(ui, row, &reached, FontId::proportional(14.0), quiet);
            at(ui, 16.0);
        }
        if let Some(rhythm) = &r.rhythm {
            let row = at(ui, 64.0);
            let words = row.with_max_x(row.left() + 220.0);
            line_in(ui, words.with_max_y(row.center().y + 2.0), rhythm.who.name(), FontId::new(24.0, theme::bold()), ink);
            line_in(ui, words.with_min_y(row.center().y + 6.0), &peak_said(rhythm.peak), FontId::proportional(14.0), quiet);
            hour_bars(ui, Rect::from_min_max(pos2(words.right() + 16.0, row.top() + 6.0), row.max - vec2(0.0, 4.0)), &rhythm.hours, rhythm.peak, accent, quiet.gamma_multiply(0.45));
            at(ui, 20.0);
        }
    }

    // The spotlight: the top artist large, the next two beside; then the songs and
    // the album.
    let heading = |ui: &mut Ui, text: &str| {
        let r = at(ui, 28.0);
        line_in(ui, r.with_max_y(r.top() + 18.0), text, FontId::new(14.0, theme::bold()), quiet);
    };
    if !card.artists.is_empty() {
        heading(ui, "Top artists");
        let row = at(ui, 200.0);
        // The top artist large and the next two beside, the three spread over the whole
        // row (they kept to its left, with 128 points of nothing at its right), each
        // name centred under its picture.
        let big = 168.0;
        let small: f32 = 120.0;
        let shown = card.artists.len().min(3);
        let slots = spotlight_slots(row.width(), big, small, shown);
        for (i, a) in card.artists.iter().take(shown).enumerate() {
            let (x, side) = (row.left() + slots[i], if i == 0 { big } else { small });
            let art = Rect::from_min_size(pos2(x, row.top() + if i == 0 { 0.0 } else { (big - small) / 2.0 }), vec2(side, side));
            if i == 0 {
                ui.painter().circle_filled(art.center(), big / 2.0 + 5.0, accent.gamma_multiply(0.35));
            }
            cover(ui, art, a.art.as_deref(), side / 2.0, &a.name, Kind::Artist);
            rank(ui, art.left_top() + vec2(side * 0.15, side * 0.15), i);
            let font = if i == 0 { FontId::new(17.0, theme::bold()) } else { FontId::proportional(14.0) };
            let room = (side + 16.0).min(row.width() / shown as f32);
            let name_at = Rect::from_center_size(pos2(art.center().x, row.top() + big + 8.0 + 12.0), vec2(room, 24.0));
            // (Kept on the card: the first's and the last's would reach past its edges.)
            let name_at = name_at.translate(vec2((row.left() - name_at.left()).max(0.0) + (row.right() - name_at.right()).min(0.0), 0.0));
            let wide = ui.painter().layout_no_wrap(a.name.clone(), font.clone(), ink).size().x;
            line_in(ui, if wide <= room { Rect::from_center_size(name_at.center(), vec2(wide, 24.0)) } else { name_at }, &a.name, font, ink);
        }
        at(ui, 12.0);
    }
    if !card.songs.is_empty() {
        heading(ui, "Top songs");
        for (i, s) in card.songs.iter().take(3).enumerate() {
            let row = at(ui, 62.0);
            figure(ui, pos2(row.left() + 8.0, row.center().y), Align2::CENTER_CENTER, &(i + 1).to_string(), FontId::new(16.0, theme::bold()), quiet);
            let art = Rect::from_min_size(pos2(row.left() + 26.0, row.center().y - 26.0), vec2(52.0, 52.0));
            cover(ui, art, s.art.as_deref(), 8.0, &s.name, Kind::Album);
            let words = Rect::from_min_max(pos2(art.right() + 14.0, art.top() + 2.0), pos2(row.right(), art.bottom() - 2.0));
            line_in(ui, words.with_max_y(words.center().y + 2.0), &s.name, FontId::new(17.0, theme::bold()), ink);
            line_in(ui, words.with_min_y(words.center().y + 4.0), &s.by, FontId::proportional(14.0), quiet);
        }
        at(ui, 12.0);
    }
    let row_of = |ui: &mut Ui, title: &str, pick: &Pick, by: &str, kind: Kind| {
        heading(ui, title);
        let row = at(ui, 76.0);
        let art = Rect::from_min_size(pos2(row.left(), row.center().y - 34.0), vec2(68.0, 68.0));
        cover(ui, art, pick.art.as_deref(), 10.0, &pick.name, kind);
        let words = Rect::from_min_max(pos2(art.right() + 16.0, art.top() + 6.0), pos2(row.right(), art.bottom() - 6.0));
        line_in(ui, words.with_max_y(words.center().y + 2.0), &pick.name, FontId::new(18.0, theme::bold()), ink);
        line_in(ui, words.with_min_y(words.center().y + 4.0), by, FontId::proportional(14.0), quiet);
        at(ui, 12.0);
    };
    if let Some(album) = &card.album {
        row_of(ui, "Top album", album, &album.by, Kind::Album);
    }
    if let Some(list) = &card.list {
        let by = if list.by.is_empty() { "Playlist" } else { list.by.as_str() };
        row_of(ui, "Showcased playlist", list, by, Kind::Playlist);
    }
    if !empty {
        if let Some((song, times, day)) = &r.on_repeat {
            row_of(ui, "On repeat", song, &with_by(&song.by, &repeat_said(*times, *day, card.today)), Kind::Album);
        }
        if let Some((song, new)) = &r.find {
            row_of(ui, "Top find", song, &with_by(&song.by, &find_said(*new)), Kind::Album);
        }
        if !r.sources.is_empty() {
            heading(ui, "Played from");
            let row = at(ui, 44.0);
            share_bar(ui, row.with_max_y(row.top() + 10.0), &r.sources, &[accent, crate::poster::readable(p.accent2, p.bg.to_opaque(), crate::poster::MIN_CONTRAST), quiet]);
            line_in(ui, row.with_min_y(row.top() + 18.0), &sources_said(&r.sources), FontId::proportional(16.0), ink);
            at(ui, 12.0);
        }
        if !r.dna.is_empty() {
            heading(ui, "Your sound");
            let colours = [accent, crate::poster::readable(p.accent2, p.bg.to_opaque(), crate::poster::MIN_CONTRAST), quiet];
            for (i, (family, pct)) in r.dna.iter().enumerate() {
                let row = at(ui, 30.0);
                sound_row(ui, row, family, *pct, colours[i % 3], FontId::proportional(15.0), ink, quiet);
            }
            if !r.styles.is_empty() {
                let row = at(ui, 24.0);
                line_in(ui, row, &r.styles.join(" \u{b7} "), FontId::proportional(14.0), quiet);
            }
            at(ui, 12.0);
        }
    }

    // Whose it is, for a picture passed around.
    at(ui, 6.0);
    let foot = at(ui, 18.0);
    ui.painter().hline(foot.x_range(), foot.top() - 10.0, Stroke::new(1.0, p.border));
    crate::poster::footer_mark(ui, foot.translate(vec2(0.0, 4.0)), &format!("{name}'s listening \u{b7} {span}"));
    at(ui, pad - 6.0);

    let rect = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    // The wash: their covers, blurred, fading down the top of the card; or the
    // accent's while they are read, or if there are none.
    let covers: Vec<String> = card.artists.iter().chain(&card.songs).chain(&card.album).filter_map(|a| a.art.clone()).collect();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ("stats-card", name, &covers).hash(&mut h);
        h.finish()
    };
    let wash = crate::poster::ambient_texture(ui.ctx(), key, || covers.clone());
    let hero = Rect::from_min_size(rect.min, vec2(rect.width(), 320.0f32.min(rect.height()))).shrink(1.0);
    ui.painter().set(
        back,
        egui::Shape::Vec(vec![
            egui::epaint::RectShape::new(rect, CornerRadius::same(16), p.bg.to_opaque(), Stroke::new(1.0, p.border), egui::StrokeKind::Inside).into(),
            crate::recap::wash(hero, 15.0, wash.as_ref().map(|t| t.id()), p.accent2.gamma_multiply(0.2)),
        ]),
    );
}

/// Where the spotlight's pictures start along a row `width` wide: the first `big`, the
/// others `small`, `shown` in all; spread evenly from one end of the row to the other
/// (one alone, centred).
fn spotlight_slots(width: f32, big: f32, small: f32, shown: usize) -> Vec<f32> {
    if shown <= 1 {
        return vec![((width - big) / 2.0).max(0.0)];
    }
    let gap = ((width - big - small * (shown - 1) as f32) / (shown - 1) as f32).max(0.0);
    (0..shown).map(|i| if i == 0 { 0.0 } else { big + gap + (i - 1) as f32 * (small + gap) }).collect()
}

/// A count as the card and its picture say it: "1,284" (as the Stats page does).
fn thousands(n: u64) -> String {
    crate::catalog::grouped(n)
}

/// What a card draws, for its tests: every shape, and its texts with whether each is
/// written whole (`poster::guard` reads a text cut short as the whole of it).
#[cfg(test)]
pub(crate) mod probe {
    use super::*;
    use eframe::egui::{Shape, epaint::ClippedShape};

    /// A text as drawn: its words, where (as cut by its clip), how wide it is laid out,
    /// and whether all of it is there (not ended in "…", not cut by its clip).
    #[derive(Clone, Debug)]
    pub struct Text {
        pub text: String,
        pub rect: Rect,
        pub wide: f32,
        pub tall: f32,
        pub whole: bool,
    }

    /// What `add` draws in a window `size` big, at one pixel a point, the theme's
    /// fonts in: the third frame's shapes (once fonts and sizes have settled).
    pub fn shapes(size: egui::Vec2, mut add: impl FnMut(&mut Ui)) -> Vec<ClippedShape> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut shapes = Vec::new();
        for frame in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), time: Some(frame as f64 * 0.1), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| add(ui));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        shapes
    }

    fn walk<'a>(s: &'a Shape, clip: Rect, out: &mut Vec<(&'a Shape, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Noop => {}
            s => out.push((s, clip)),
        }
    }

    /// Every shape among `shapes` that is one thing drawn, with its clip.
    pub fn leaves(shapes: &[ClippedShape]) -> Vec<(&Shape, Rect)> {
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    /// Every visible text among `shapes`.
    pub fn texts(shapes: &[ClippedShape]) -> Vec<Text> {
        leaves(shapes)
            .into_iter()
            .filter_map(|(s, clip)| match s {
                Shape::Text(t) => {
                    let laid = t.galley.rect.translate(t.pos.to_vec2());
                    let rect = laid.intersect(clip);
                    let seen = rect.width() > 0.0 && rect.height() > 0.0 && !t.galley.text().trim().is_empty();
                    let whole = !t.galley.elided && (rect.width() - laid.width()).abs() <= 0.5 && (rect.height() - laid.height()).abs() <= 0.5;
                    seen.then(|| Text { text: t.galley.text().to_owned(), rect, wide: laid.width(), tall: laid.height(), whole })
                }
                _ => None,
            })
            .collect()
    }

    /// Every scrollbar drawn among `shapes`, as egui draws one: its track, then its
    /// handle on it, as wide. Each as (the handle as cut by its clip, its colour).
    pub fn scroll_bars(shapes: &[ClippedShape]) -> Vec<(Rect, egui::Color32)> {
        let leaves = leaves(shapes);
        leaves
            .windows(2)
            .filter_map(|two| match (two[0].0, two[1].0) {
                (Shape::Rect(track), Shape::Rect(handle)) => {
                    let (t, h) = (track.rect, handle.rect);
                    let bar = t.x_range() == h.x_range() && t.width() > 0.0 && t.width() <= 12.5 && t.height() >= 24.0 && t.top() <= h.top() && h.bottom() <= t.bottom() && track.stroke.is_empty() && handle.stroke.is_empty();
                    let seen = h.intersect(two[1].1);
                    (bar && handle.fill.a() > 0 && seen.is_positive()).then_some((seen, handle.fill))
                }
                _ => None,
            })
            .collect()
    }

    /// Where everything drawn among `shapes` is, each as cut by its clip.
    pub fn bounds(shapes: &[ClippedShape]) -> Vec<Rect> {
        leaves(shapes).into_iter().map(|(s, clip)| s.visual_bounding_rect().intersect(clip)).filter(|r| r.is_positive()).collect()
    }

    /// Every two texts written over each other by 1 x 2 points or more.
    pub fn overlaps(texts: &[Text]) -> Vec<String> {
        let as_guard: Vec<crate::poster::guard::Text> = texts.iter().map(|t| crate::poster::guard::Text { text: t.text.clone(), rect: t.rect }).collect();
        crate::poster::guard::overlaps(&as_guard)
    }

    fn pick(name: &str, by: &str) -> Pick {
        Pick { name: name.into(), by: by.into(), art: None }
    }

    /// A card with all it can hold, in names short enough to be written whole, and a
    /// streak of `streak` days.
    pub fn full_card(streak: u32) -> Card {
        Card {
            span: Span::Month,
            artists: vec![pick("Ana", ""), pick("Bo", ""), pick("Cy", "")],
            songs: vec![pick("First song", "Ana"), pick("Second song", "Bo"), pick("Third song", "Cy")],
            album: Some(pick("An album", "Ana")),
            hours: Some(36.0),
            plays: Some(1_284),
            streak: Some(streak),
            since: Some(19_500),
            list: Some(pick("Late nights", "")),
            ..Default::default()
        }
    }

    /// `full_card`, with all one's own card tells besides.
    pub fn rich_card(streak: u32) -> Card {
        let mut hours = [0u32; 24];
        for (h, n) in [(21, 4), (22, 9), (23, 14), (0, 11), (1, 6), (2, 2), (13, 3), (18, 4)] {
            hours[h] = n;
        }
        Card {
            today: crate::stats::from_civil(2026, 12, 10),
            rich: Rich {
                rhythm: Rhythm::of(hours, 12),
                sources: vec![("YouTube", 58), ("Local files", 24), ("SoundCloud", 18)],
                on_repeat: Some((pick("On a loop", "Ana"), 9, crate::stats::from_civil(2026, 12, 4))),
                find: Some((pick("Fresh find", "Bo"), 23)),
                best_streak: Some(41),
                milestones: vec!["1,000 plays".into(), "100 hours".into()],
                dna: vec![("Electronic", 62), ("Hip-hop", 25), ("Funk & soul", 13)],
                styles: vec!["Deep House".into(), "Techno".into(), "Boom Bap".into()],
                coverage: 87,
            },
            ..full_card(streak)
        }
    }
}

/// What tells the small picture when to be made again tells a face by its bytes, not
/// by where they are kept: the same face kept somewhere else is the same, and another
/// one is another, wherever it is kept (a new face kept where the old one was went
/// unnoticed). The name and what the card shows tell too.
#[test]
fn the_small_pictures_stamp_tells_a_face_by_its_bytes() {
    let card = probe::full_card(23);
    let (one, same, other) = (std::sync::Arc::new(vec![1u8; 64]), std::sync::Arc::new(vec![1u8; 64]), std::sync::Arc::new(vec![2u8; 64]));
    assert_ne!(std::sync::Arc::as_ptr(&one), std::sync::Arc::as_ptr(&same));
    let of = |name: &'static str, pic: Option<&std::sync::Arc<Vec<u8>>>, card: &Card| stamp(&Who { name, pic, own: true }, card);
    assert_eq!(of("Kay", Some(&one), &card), of("Kay", Some(&same), &card), "the same face, kept elsewhere, is taken for another");
    assert_ne!(of("Kay", Some(&one), &card), of("Kay", Some(&other), &card), "another face is taken for the same");
    assert_ne!(of("Kay", Some(&one), &card), of("Kay", None, &card));
    assert_ne!(of("Kay", Some(&one), &card), of("Jo", Some(&one), &card));
    assert_ne!(of("Kay", Some(&one), &card), of("Kay", Some(&one), &Card { plays: Some(1), ..card.clone() }));
    assert_ne!(of("Kay", Some(&one), &card), of("Kay", Some(&one), &Card { span: Span::Week, ..card.clone() }));
}

/// A friend's card with its taste match: the share, who both play, its button; all of
/// it whole and clear of the rest, and none on one's own.
#[cfg(test)]
mod taste_drawn_tests {
    use super::*;

    fn taste(artists: &[&str]) -> Taste {
        let t = |n: &str| crate::api::Track { uri: format!("youtube:{n}"), name: n.into(), artists: "A".into(), ..Default::default() };
        Taste { pct: 72, artists: artists.iter().map(|a| a.to_string()).collect(), blend: vec![t("One"), t("Two"), t("Three")] }
    }

    /// Clicking "Blend queue" on a friend's card asks for the blend: its songs, in order
    /// (it did nothing: what the card's tops said after it took its place).
    #[test]
    fn clicking_blend_queue_asks_for_the_blend() {
        let card = probe::full_card(23);
        let t = taste(&["Ana", "Bo"]);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let size = vec2(340.0, 2000.0);
        let mut button = None;
        let mut asked = None;
        for frame in 0..8 {
            let events = match (frame, button) {
                (4, Some(at)) => vec![egui::Event::PointerMoved(at)],
                (5, Some(at)) => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }],
                (6, Some(at)) => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }],
                _ => vec![],
            };
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), time: Some(frame as f64 * 0.1), events, ..Default::default() };
            let mut did = None;
            let mut out = ctx.run_ui(input, |ui| {
                ui.set_width(340.0);
                did = show_matched(ui, &Who { name: "Alex Doe", pic: None, own: false }, &Body::Card(&card), Some(&t));
            });
            out.textures_delta.clear();
            if did.is_some() {
                asked = did;
            }
            if button.is_none() {
                button = probe::texts(&out.shapes).iter().find(|x| x.text == "Blend queue").map(|x| x.rect.center());
            }
        }
        assert!(button.is_some(), "no Blend queue button");
        match asked {
            Some(Did::Blend(songs)) => assert_eq!(songs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three"]),
            Some(_) => panic!("clicking Blend queue asked for something else"),
            None => panic!("clicking Blend queue asked for nothing"),
        }
    }

    #[test]
    fn a_friends_card_says_what_both_play_and_offers_a_blend() {
        for width in [330.0, 340.0] {
            for (artists, line) in [
                (vec!["Ana", "Bo"], "In common: Ana, Bo"),
                (vec![], "No artist in common yet"),
                // Too long to name all: as many as fit, then how many more, or how many;
                // never cut (see `both_play`).
                (vec!["Vela", "Mono Harbor", "The Lamplighters"], ""),
                (vec!["Los Ángeles Azules & Natalia Lafourcade", "Bo"], "2 artists in common"),
            ] {
                let card = probe::full_card(23);
                let t = taste(&artists);
                let shapes = probe::shapes(vec2(width, 2000.0), |ui| {
                    ui.set_width(width);
                    show_matched(ui, &Who { name: "Alex Doe", pic: None, own: false }, &Body::Card(&card), Some(&t));
                });
                let texts = probe::texts(&shapes);
                let all: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
                for said in ["taste match", line, "Blend queue"].into_iter().filter(|s| !s.is_empty()) {
                    assert!(texts.iter().any(|t| t.text == said && t.whole), "{width}: {said:?} isn't whole among {all:?}");
                }
                let both = texts.iter().find(|t| t.text.starts_with("In common") || t.text.ends_with("in common") || t.text.starts_with("No artist")).expect("what both play");
                assert!(both.whole && !both.text.contains('\u{2026}'), "{width}: {:?} is cut", both.text);
                // "72%" as figures, digit by digit.
                assert!(texts.iter().any(|t| t.text == "%"), "{all:?}");
                assert!(probe::overlaps(&texts).is_empty(), "{width}: {:#?}", probe::overlaps(&texts));
            }
        }
        // One's own card has none: there is nothing to match against oneself.
        let card = probe::full_card(23);
        let t = taste(&["Ana"]);
        let texts = crate::poster::guard::drawn_whole(330.0, |ui| {
            ui.set_width(330.0);
            show_matched(ui, &Who { name: "Kay", pic: None, own: true }, &Body::Card(&card), Some(&t));
        });
        assert!(!texts.iter().any(|t| t.text.contains("taste match") || t.text == "Blend queue"));
    }
}

/// What one's own card tells besides, drawn: on the card and on its picture, all of
/// it whole and nothing over anything; and none of it of too little listening.
#[cfg(test)]
mod rich_drawn_tests {
    use super::*;

    const SAID: [&str; 8] = ["Listening rhythm", "Night Owl", "Played from", "58% YouTube \u{b7} 24% Local files \u{b7} 18% SoundCloud", "Your sound", "Electronic", "On repeat", "Top find"];

    #[test]
    fn ones_own_card_tells_its_rhythm_places_sound_and_highlights_writing_nothing_over_anything() {
        for width in [330.0, 340.0] {
            for own in [true, false] {
                let card = probe::rich_card(23);
                let texts = crate::poster::guard::drawn_whole(width, |ui| {
                    ui.set_width(width);
                    let who = Who { name: "Kay", pic: None, own };
                    if own {
                        show_own(ui, &who, &card, &Tools { making: None, copied: false, shared: true, ..Default::default() });
                    } else {
                        show(ui, &who, &Body::Card(&card));
                    }
                });
                let all: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
                for said in SAID {
                    assert!(texts.iter().any(|t| t.text == said), "{width} own {own}: {said:?} isn't written whole among {all:?}");
                }
                assert!(texts.iter().any(|t| t.text.starts_with("Peak ")), "{all:?}");
                assert!(texts.iter().any(|t| t.text.contains("9\u{d7} on Dec 4")), "{all:?}");
                let over = crate::poster::guard::overlaps(&texts);
                assert!(over.is_empty(), "{width} own {own}: {over:#?}");
            }
            // And whole, nothing cut: the place shares and the personality above all.
            let shapes = probe::shapes(vec2(width, 3000.0), |ui| {
                ui.set_width(width);
                show(ui, &Who { name: "Kay", pic: None, own: true }, &Body::Card(&probe::rich_card(23)));
            });
            let cut: Vec<probe::Text> = probe::texts(&shapes).into_iter().filter(|t| !t.whole && SAID.contains(&t.text.as_str())).collect();
            assert!(cut.is_empty(), "{width}: {cut:?}");
        }
    }

    #[test]
    fn the_pictures_tell_it_too_writing_nothing_over_anything() {
        let texts = crate::poster::guard::drawn_whole(crate::poster::CARD, |ui| {
            ui.set_width(crate::poster::CARD);
            poster(ui, "Kay", None, &probe::rich_card(23));
        });
        let all: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        for said in ["Night Owl", "58% YouTube \u{b7} 24% Local files \u{b7} 18% SoundCloud", "Electronic", "On repeat"] {
            assert!(texts.iter().any(|t| t.text == said), "{said:?} not among {all:?}");
        }
        let over = crate::poster::guard::overlaps(&texts);
        assert!(over.is_empty(), "{over:#?}");
    }

    /// A card of little listening tells nothing besides: no empty heading, no rhythm of
    /// nothing, no "0%".
    #[test]
    fn a_card_of_little_listening_tells_nothing_besides() {
        let card = Card { rich: Rich::default(), ..probe::full_card(1) };
        let texts = crate::poster::guard::drawn_whole(330.0, |ui| {
            ui.set_width(330.0);
            show_own(ui, &Who { name: "Kay", pic: None, own: true }, &card, &Tools { making: None, copied: false, shared: true, ..Default::default() });
        });
        // (Matched whatever its case: the card writes "41-day best streak".)
        for never in ["Listening rhythm", "Played from", "Your sound", "On repeat", "Top find", "0%", "best streak", "1,000 plays"] {
            assert!(!texts.iter().any(|t| t.text.to_lowercase().contains(&never.to_lowercase())), "{never}");
        }
        let texts = crate::poster::guard::drawn_whole(crate::poster::CARD, |ui| {
            ui.set_width(crate::poster::CARD);
            poster(ui, "Kay", None, &card);
        });
        for never in ["Night Owl", "Played from", "Your sound", "0%"] {
            assert!(!texts.iter().any(|t| t.text.contains(never)), "{never}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_said_in_thousands() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_284), "1,284");
        assert_eq!(thousands(12_345_678), "12,345,678");
    }

    #[test]
    fn a_span_is_never_sent_and_an_empty_card_is_empty_in_either() {
        let card = Card { span: Span::AllTime, plays: Some(3), ..Default::default() };
        let sent = serde_json::to_value(&card).unwrap();
        assert!(sent.get("span").is_none(), "{sent}");
        let back: Card = serde_json::from_value(sent).unwrap();
        assert_eq!(back.span, Span::Month);
        assert!(Card { span: Span::AllTime, ..Default::default() }.is_empty());
        assert_eq!(Span::Month.label(), "This month (30d)");
        assert_eq!(Span::AllTime.label(), "All-Time");
    }

    fn pick(name: &str, by: &str) -> Pick {
        Pick { name: name.into(), by: by.into(), art: None }
    }

    /// A heavy listener's card with long names: six figures of plays, a streak of 1101.
    fn long_card(span: Span) -> Card {
        let artist = "Los Ángeles Azules & Natalia Lafourcade";
        Card {
            span,
            artists: vec![pick(artist, ""), pick("Сергей Прокофьев и Симфонический оркестр", ""), pick("宇多田ヒカル", "")],
            songs: vec![pick("Nunca Es Suficiente (En Vivo Desde El Auditorio Nacional)", artist), pick("Ünïcødé — a song title far longer than any card has room for", "Ólafur Arnalds & Nils Frahm"), pick("花に亡霊", "ヨルシカ")],
            album: Some(pick("Ἀγαπητέ — an album with a name of a hundred letters and more, to see how it is cut", "Ελένη Καραΐνδρου")),
            hours: Some(1874.0),
            plays: Some(142_819),
            streak: Some(1101),
            since: Some(19_500),
            list: Some(pick("Late night drives — a playlist with an extremely long name that has to be cut", "")),
            ..Default::default()
        }
    }

    /// The card at 330 points (as beside the party's list), a friend's and one's own
    /// with its span and its picture's buttons on it, and its picture (600): no two
    /// texts written over each other, and its figures whole: "1,101 d", never "1101 d…".
    #[test]
    fn a_stats_card_with_long_counts_and_streaks_writes_nothing_over_anything() {
        for span in [Span::Month, Span::AllTime] {
            let card = long_card(span);
            for own in [false, true] {
                let texts = crate::poster::guard::drawn_whole(330.0, |ui| {
                    ui.set_width(330.0);
                    let who = Who { name: "Nguyễn Thị Minh Anh \u{2661} 東京の夜 and Many More Words", pic: None, own };
                    if own {
                        show_own(ui, &who, &card, &Tools { making: None, copied: false, shared: false, ..Default::default() });
                    } else {
                        show(ui, &who, &Body::Card(&card));
                    }
                });
                let over = crate::poster::guard::overlaps(&texts);
                assert!(over.is_empty(), "{span:?} own {own}: {over:#?}");
                for whole in ["142,819", "1,101 d", "Plays", "Streak"] {
                    assert!(texts.iter().any(|t| t.text == whole), "{span:?}: {whole} not written whole: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
                }
                assert!(!texts.iter().any(|t| t.text.contains("Songs") || t.text.contains("songs played") || t.text.contains("days streak")));
            }
            let texts = crate::poster::guard::drawn_whole(crate::poster::CARD, |ui| {
                ui.set_width(crate::poster::CARD);
                poster(ui, "Nguyễn Thị Minh Anh \u{2661} 東京の夜 and Many More Words", None, &card);
            });
            let over = crate::poster::guard::overlaps(&texts);
            assert!(over.is_empty(), "{span:?} picture: {over:#?}");
            // (The picture says its streak as it did: the days large, by "day streak".)
            assert!(texts.iter().any(|t| t.text == "day streak") && !texts.iter().any(|t| t.text == "Streak" || t.text.ends_with(" d")), "{span:?} picture: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
        }
    }

    /// A card as a friend's is drawn, `width` wide: everything drawn.
    fn card_drawn(width: f32, streak: u32) -> Vec<egui::epaint::ClippedShape> {
        let card = probe::full_card(streak);
        probe::shapes(vec2(width, 2000.0), |ui| {
            ui.set_width(width);
            show(ui, &Who { name: "Alex", pic: None, own: false }, &Body::Card(&card));
        })
    }

    /// On a friend's card the three artists take the row's width, a third each, and a
    /// name too long for its third goes on two lines: "The Lamplighters" whole, centred
    /// under its picture (it was "The Lampli…", a quarter of the row empty beside it).
    #[test]
    fn a_friends_top_artists_take_the_row_and_their_names_are_whole() {
        for width in [330.0, 340.0] {
            let mut card = probe::full_card(23);
            card.artists = ["Vela", "Mono Harbor", "The Lamplighters"].map(|n| Pick { name: n.into(), by: String::new(), art: None }).to_vec();
            let shapes = probe::shapes(vec2(width, 2000.0), |ui| {
                ui.set_width(width);
                show(ui, &Who { name: "Alex", pic: None, own: false }, &Body::Card(&card));
            });
            let texts = probe::texts(&shapes);
            let faces: Vec<Rect> = probe::leaves(&shapes)
                .into_iter()
                .filter_map(|(s, _)| match s {
                    egui::Shape::Rect(r) if r.rect.width() >= 60.0 && (r.rect.width() - r.rect.height()).abs() < 1.0 && f32::from(r.corner_radius.nw) >= r.rect.width() / 2.0 - 2.0 => Some(r.rect),
                    _ => None,
                })
                .fold(Vec::<Rect>::new(), |mut seen, r| {
                    if !seen.iter().any(|s| (s.center() - r.center()).length() < 2.0) {
                        seen.push(r);
                    }
                    seen
                });
            assert_eq!(faces.len(), 3, "{width}: {faces:?}");
            // (As much room after the last as before the first: no empty end.)
            let first = faces.iter().map(|f| f.left()).fold(f32::INFINITY, f32::min);
            let last = faces.iter().map(|f| f.right()).fold(0.0, f32::max);
            assert!((width - last) - first <= 8.0, "{width}: the faces run {first}..{last}, {} empty at the row's end", width - last);
            for name in ["Vela", "Mono Harbor", "The Lamplighters"] {
                let parts: Vec<_> = texts.iter().filter(|t| t.text == name || t.text.replace('\n', " ") == name).collect();
                let t = parts.first().unwrap_or_else(|| panic!("{width}: {name} isn't written: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>()));
                assert!(t.whole, "{width}: {name:?} is cut");
                let face = faces.iter().min_by(|a, b| (a.center().x - t.rect.center().x).abs().total_cmp(&(b.center().x - t.rect.center().x).abs())).unwrap();
                assert!((t.rect.center().x - face.center().x).abs() <= 1.5, "{width}: {name:?} is {} off its picture's middle", t.rect.center().x - face.center().x);
            }
        }
    }

    /// Every heading has room under it: 5 points at least between its line and what
    /// it is over (there were under 2: "This month (30d)" sat on its tiles).
    #[test]
    fn a_heading_never_crowds_what_is_under_it() {
        for width in [330.0, 340.0] {
            let shapes = card_drawn(width, 23);
            let (texts, bounds) = (probe::texts(&shapes), probe::bounds(&shapes));
            for heading in [Span::Month.label(), "Top artists", "Top songs", "Top album", "Showcased playlist"] {
                let at = texts.iter().find(|t| t.text == heading).unwrap_or_else(|| panic!("{heading} isn't written")).rect;
                // (What starts under its line: not what is beside it.)
                let under = bounds.iter().filter(|r| r.top() >= at.bottom() - 4.0).map(|r| r.top()).fold(f32::INFINITY, f32::min);
                assert!(under - at.bottom() >= 5.0, "{width}: {heading} ends at {}, what is under it starts at {under}", at.bottom());
            }
        }
    }

    /// On one's own card the span's switch (Week | 30d | Year | All) keeps clear of the figures
    /// under it: 8 points at least between its track and the tiles (there were about
    /// 2: the track, taller than the heading's line, hung under it onto "Streak"), as
    /// "Top artists" and "Top songs" have under theirs. And it stays on the heading's line.
    #[test]
    fn the_span_switch_keeps_clear_of_the_figures_under_it() {
        for width in [330.0, 340.0] {
            for span in Span::ALL {
                let card = Card { span, ..probe::full_card(23) };
                let shapes = probe::shapes(vec2(width, 2000.0), |ui| {
                    ui.set_width(width);
                    show_own(ui, &Who { name: "Kay", pic: None, own: true }, &card, &Tools { making: None, copied: false, shared: true, ..Default::default() });
                });
                let texts = probe::texts(&shapes);
                // (The rightmost so worded: "All-Time" is the heading too, of that span.)
                let at = |words: &str| texts.iter().filter(|t| t.text == words).max_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).unwrap_or_else(|| panic!("{width}: {words:?} isn't written")).rect;
                // (A filled shape around `inside`, the smallest: the switch's track around
                // both its words, a figure's tile around its name.)
                let around = |inside: &[Rect]| {
                    probe::leaves(&shapes)
                        .into_iter()
                        .filter_map(|(s, _)| match s {
                            egui::Shape::Rect(r) if inside.iter().all(|i| r.rect.contains_rect(*i)) && r.rect.width() < width - 40.0 => Some(r.rect),
                            _ => None,
                        })
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                        .unwrap_or_else(|| panic!("{width}: nothing drawn around {inside:?}"))
                };
                let track = around(&[at("Week"), at("30d"), at("Year"), at("All")]);
                assert!((track.height() - SWITCH_TALL).abs() <= 0.01, "{width} {span:?}: the track {track:?}");
                for name in ["Listened", "Plays", "Streak"] {
                    let tile = around(&[at(name)]);
                    assert!(track.bottom() + 8.0 <= tile.top() + 0.01, "{width} {span:?}: the switch ends at {}, {name}'s tile starts at {}", track.bottom(), tile.top());
                    assert!(tile.top() - track.bottom() <= 10.0, "{width} {span:?}: {} points under the switch", tile.top() - track.bottom());
                }
                // The heading is in the middle of the track's height, beside it.
                let heading = texts.iter().find(|t| t.text == span.label()).unwrap().rect;
                assert!((heading.center().y - track.center().y).abs() <= 2.0 && heading.right() < track.left(), "{width} {span:?}: {heading:?} by {track:?}");
            }
        }
    }

    /// The songs', the album's and the playlist's names start on one line down the
    /// card (the album's and the playlist's were 10 points left of the songs').
    #[test]
    fn the_songs_the_album_and_the_playlist_are_named_on_one_rail() {
        for width in [330.0, 340.0] {
            let texts = probe::texts(&card_drawn(width, 23));
            let left = |name: &str| texts.iter().find(|t| t.text == name).unwrap_or_else(|| panic!("{name} isn't written")).rect.left();
            let rail = left("First song");
            for name in ["Second song", "Third song", "An album", "Late nights", "Playlist"] {
                assert!((left(name) - rail).abs() <= 0.5, "{width}: {name} starts at {}, the songs at {rail}", left(name));
            }
            // (And the songs' rail is where it was: their place, then their cover.)
            assert!((rail - (14.0 + 64.0)).abs() <= 0.5, "{width}: {rail}");
        }
    }

    /// The streak's tile is written whole, its name and its days, the shortest streak
    /// and the longest: "Day streak" was cut to "Day stre…" in a row of three.
    #[test]
    fn the_streak_tile_is_written_whole() {
        for width in [330.0, 340.0] {
            // (The room for a tile's name: its tile, less its padding and its icon.)
            let room = (width - 28.0 - 16.0) / 3.0 - 20.0 - 15.0;
            for (days, said) in [(1, "1 d"), (23, "23 d"), (1101, "1,101 d")] {
                let texts = probe::texts(&card_drawn(width, days));
                let cut: Vec<&probe::Text> = texts.iter().filter(|t| !t.whole).collect();
                assert!(cut.is_empty(), "{width}, {days} days: cut short: {cut:?}");
                let name = texts.iter().find(|t| t.text == "Streak").unwrap_or_else(|| panic!("{width}: no Streak among {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>()));
                assert!(name.wide <= room, "{width}: Streak is {} wide in {room}", name.wide);
                // Its days at the size of the other figures: not made smaller to fit.
                let (figure, plays) = (texts.iter().find(|t| t.text == said).unwrap_or_else(|| panic!("{width}: no {said:?}")), texts.iter().find(|t| t.text == "1,284").unwrap());
                assert!((figure.tall - plays.tall).abs() <= 0.01 && (figure.rect.top() - plays.rect.top()).abs() <= 0.5, "{width}: {figure:?} {plays:?}");
            }
        }
        // Said in words on hover, and on the picture, as it was.
        assert_eq!(streak_said(23), "23-day streak");
    }

    /// One's own empty card speaks to them, never of "they": a friend's says "they".
    #[test]
    fn an_empty_card_of_ones_own_is_said_to_them() {
        for span in [Span::Month, Span::AllTime] {
            assert!(!empty_note(span, true).contains("they"), "{span:?}");
            assert!(empty_note(span, false).contains("they"));
            let texts = crate::poster::guard::drawn_whole(330.0, |ui| {
                ui.set_width(330.0);
                show(ui, &Who { name: "Kay", pic: None, own: true }, &Body::Card(&Card { span, ..Default::default() }));
            });
            assert!(texts.iter().all(|t| !t.text.contains("they share")), "{:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
        }
        assert_eq!(streak_said(12), "12-day streak");
        assert_eq!(streak_said(1101), "1,101-day streak");
    }

    /// The picture's spotlight spreads its three over the whole row (128 points were
    /// left empty at its right), one alone in the middle.
    #[test]
    fn the_pictures_spotlight_is_spread_over_its_row() {
        let slots = spotlight_slots(536.0, 168.0, 120.0, 3);
        assert_eq!(slots[0], 0.0);
        assert!((slots[2] + 120.0 - 536.0).abs() < 0.01, "{slots:?}");
        assert!(((slots[1] - 168.0) - (slots[2] - slots[1] - 120.0)).abs() < 0.01, "even gaps: {slots:?}");
        assert!((spotlight_slots(536.0, 168.0, 120.0, 1)[0] - 184.0).abs() < 0.01);
    }
}

/// The spans, a card's title, and the rules of what one's own card tells besides: none
/// of it said of too little listening.
#[cfg(test)]
mod rich_tests {
    use super::*;
    use crate::stats::from_civil;

    #[test]
    fn each_span_covers_its_days_and_a_week_starts_on_monday() {
        // Thursday 10 December 2026.
        let today = from_civil(2026, 12, 10);
        assert_eq!(Span::Week.days(today, None), (from_civil(2026, 12, 7), today));
        assert_eq!(Span::Month.days(today, None), (today - 29, today));
        assert_eq!(Span::Year.days(today, None), (from_civil(2026, 1, 1), today));
        assert_eq!(Span::AllTime.days(today, Some(today - 900)), (today - 900, today));
        // A brand-new listener's all time is today alone.
        assert_eq!(Span::AllTime.days(today, None), (today, today));
        // The week's edge: Sunday is the last of its week, Monday the first of the next.
        let (sunday, monday) = (from_civil(2026, 12, 13), from_civil(2026, 12, 14));
        assert_eq!(Span::Week.days(sunday, None), (from_civil(2026, 12, 7), sunday));
        assert_eq!(Span::Week.days(monday, None), (monday, monday));
        // On New Year's Day, the year is that day alone.
        let first = from_civil(2027, 1, 1);
        assert_eq!(Span::Year.days(first, None), (first, first));
    }

    #[test]
    fn a_years_card_is_that_year_in_music_never_wrapped() {
        let today = from_civil(2026, 12, 10);
        let title = |span| Card { span, today, ..Default::default() }.title();
        assert_eq!(title(Span::Year), "2026 in music");
        assert_eq!(title(Span::Week), "This week");
        assert_eq!(title(Span::Month), "This month");
        assert_eq!(title(Span::AllTime), "All-time");
        let src = include_str!("stats_card.rs");
        let code = &src[..src.find("mod rich_tests").unwrap()];
        assert!(!code.contains(concat!("Wrap", "ped")), "another company's campaign name");
    }

    #[test]
    fn percents_add_up_to_a_hundred_by_largest_remainders() {
        assert_eq!(percents(&[58, 24, 18]), [58, 24, 18]);
        assert_eq!(percents(&[1, 1, 1]), [34, 33, 33]);
        assert_eq!(percents(&[2, 1]), [67, 33]);
        assert_eq!(percents(&[0, 0]), [0, 0]);
        assert_eq!(percents(&[]), Vec::<u8>::new());
        assert_eq!(percents(&[5]), [100]);
        for parts in [[7u64, 13, 29, 51], [1, 1, 1, 997], [333, 333, 334, 0]] {
            assert_eq!(percents(&parts).iter().map(|p| *p as u32).sum::<u32>(), 100, "{parts:?}");
        }
    }

    #[test]
    fn where_it_was_played_from_is_said_by_share() {
        assert_eq!(sources_said(&[("YouTube", 58), ("Local files", 24), ("SoundCloud", 18)]), "58% YouTube \u{b7} 24% Local files \u{b7} 18% SoundCloud");
        assert_eq!(sources_said(&[("Spotify", 100)]), "100% Spotify");
        assert_eq!(sources_said(&[]), "");
    }

    fn hours_at(at: &[(usize, u32)]) -> [u32; 24] {
        let mut h = [0; 24];
        for (hour, n) in at {
            h[*hour] += n;
        }
        h
    }

    #[test]
    fn no_rhythm_is_told_of_a_few_plays() {
        // Two plays at 2 AM are no night owl, nor are 19 over many days, nor 40 in two days.
        assert_eq!(Rhythm::of(hours_at(&[(2, 2)]), 2), None);
        assert_eq!(Rhythm::of(hours_at(&[(2, 19)]), 10), None);
        assert_eq!(Rhythm::of(hours_at(&[(2, 40)]), 2), None);
        assert_eq!(Rhythm::of([0; 24], 0), None);
        assert!(Rhythm::of(hours_at(&[(2, 20)]), 3).is_some());
    }

    #[test]
    fn the_part_of_the_day_with_most_of_the_plays_names_the_listener() {
        let who = |at: &[(usize, u32)]| Rhythm::of(hours_at(at), 10).unwrap().who;
        assert_eq!(who(&[(23, 10), (1, 10), (14, 5)]), Personality::NightOwl);
        assert_eq!(who(&[(4, 12), (16, 8)]), Personality::NightOwl);
        assert_eq!(who(&[(6, 15), (9, 10), (20, 5)]), Personality::EarlyBird);
        assert_eq!(who(&[(12, 15), (16, 10), (20, 5)]), Personality::Daytime);
        assert_eq!(who(&[(17, 10), (22, 12), (9, 5)]), Personality::Evening);
        // Spread over the day: nobody's owl.
        assert_eq!(who(&[(2, 6), (8, 6), (14, 6), (20, 6)]), Personality::AllDay);
        // Two opposite parts tied at the most (the small hours and the afternoon):
        // neither names them.
        assert_eq!(who(&[(1, 12), (13, 12)]), Personality::AllDay);
        // Two parts side by side with most of it (the evening into the night), tied or
        // neither at 40%: the one their peak is in, never "Round the Clock" for someone
        // who never listens before 5 PM.
        assert_eq!(who(&[(8, 2), (12, 3), (17, 4), (19, 6), (20, 8), (21, 11), (22, 16), (23, 21), (0, 14), (1, 7), (2, 3)]), Personality::NightOwl);
        assert_eq!(who(&[(18, 9), (21, 10), (23, 9), (2, 9), (9, 6), (14, 7)]), Personality::Evening);
        // And spread over three parts, none leading: round the clock.
        assert_eq!(who(&[(7, 9), (13, 9), (19, 9), (1, 3)]), Personality::AllDay);
        assert_eq!(Personality::NightOwl.name(), "Night Owl");
    }

    /// Blend queue says under the pointer what it would do: a guest's count of what can
    /// go to the host, not of all the blend.
    #[test]
    fn blend_queue_says_what_would_go() {
        assert_eq!(blend_hint(0, "Sam", true), "None of these songs can go to the host yet");
        assert_eq!(blend_hint(1, "Sam", true), "Queue 1 song: Sam's top songs and yours");
        assert_eq!(blend_hint(4, "Sam", false), "Queue 4 songs: Sam's top songs and yours, one and one");
        let src = include_str!("stats_card.rs");
        assert!(!src.contains(&["taste.blend.len()", ", first_word"].concat()), "the hint counts all the blend");
    }

    /// Hours said alike on the card, its picture and its link: 9.96 is "10", not "10.0".
    #[test]
    fn hours_are_said_as_their_link_says_them() {
        assert_eq!(hours_figure(9.94), "9.9");
        assert_eq!(hours_figure(9.96), "10");
        assert_eq!(hours_figure(12.4), "12");
        assert_eq!(hours_figure(1284.0), "1,284");
        assert_eq!(hours(0.3), "0.3 h");
        let web = include_str!("web_card.rs");
        assert!(web.contains("if h < 9.95 { json!((h * 10.0).round() / 10.0) }"));
    }

    #[test]
    fn the_peak_is_the_hour_played_most_and_a_tie_goes_by_the_hours_around_it() {
        let peak = |at: &[(usize, u32)]| Rhythm::of(hours_at(at), 10).unwrap().peak;
        assert_eq!(peak(&[(23, 15), (22, 5), (9, 3)]), 23);
        // 9 and 21 tied: 21 has more around it.
        assert_eq!(peak(&[(9, 10), (21, 10), (22, 4)]), 21);
        // Tied all round: the earlier.
        assert_eq!(peak(&[(9, 10), (21, 10)]), 9);
        // Around midnight, the hours either side of it count (23 beside 0).
        assert_eq!(peak(&[(0, 10), (12, 10), (23, 3)]), 0);
    }
}

/// The picture in each shape of a fixed size and each skin: nothing written over
/// anything, nothing out of the card, no word too small for a phone, and the shape
/// exactly the size it says.
#[cfg(test)]
mod format_tests {
    use super::*;
    use crate::poster::{Format, SKINS, Skin};
    use eframe::egui::Shape;

    /// A text as drawn on a picture: its words, where, its size, and whether whole.
    #[derive(Debug)]
    struct Said {
        text: String,
        rect: Rect,
        /// Where it is laid out, before its clip cuts it (what is out of the card is
        /// out of this; `rect`, cut by the card's clip, never is).
        laid: Rect,
        size: f32,
        whole: bool,
    }

    fn walk(s: &Shape, clip: Rect, out: &mut Vec<Said>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(t) => {
                let laid = t.galley.rect.translate(t.pos.to_vec2());
                let rect = laid.intersect(clip);
                let text = t.galley.text().to_owned();
                if rect.is_positive() && !text.trim().is_empty() {
                    let size = t.galley.job.sections.iter().map(|s| s.format.font_id.size).fold(f32::INFINITY, f32::min);
                    out.push(Said { text, whole: !t.galley.elided && (rect.width() - laid.width()).abs() <= 0.5 && (rect.height() - laid.height()).abs() <= 0.5, rect, laid, size });
                }
            }
            _ => {}
        }
    }

    /// The picture of `card` in `format`, in the colours `skin` lends: its card's room
    /// and what is written on it.
    fn drawn(card: &Card, name: &str, format: Format, skin: &Skin) -> (Rect, Vec<Said>) {
        let _lent = skin.palette().map(crate::theme::lend);
        let size = format.points().unwrap();
        let room = Rect::from_min_size(pos2(crate::poster::FRAME, crate::poster::FRAME), size - vec2(2.0, 2.0) * crate::poster::FRAME);
        let shapes = probe::shapes(size, |ui| {
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)));
            inner.set_clip_rect(room);
            poster_fixed(&mut inner, name, None, card, format);
        });
        let mut out = Vec::new();
        for cs in &shapes {
            walk(&cs.shape, cs.clip_rect, &mut out);
        }
        (room, out)
    }

    fn cards() -> Vec<(&'static str, &'static str, Card)> {
        let today = crate::stats::from_civil(2026, 12, 10);
        let long = Card {
            span: Span::Year,
            today,
            artists: vec![Pick { name: "Los Ángeles Azules & Natalia Lafourcade".into(), ..Default::default() }, Pick { name: "宇多田ヒカル".into(), ..Default::default() }, Pick { name: "Сергей Прокофьев".into(), ..Default::default() }],
            songs: vec![Pick { name: "Nunca Es Suficiente (En Vivo Desde El Auditorio Nacional)".into(), by: "Los Ángeles Azules".into(), art: None }, Pick { name: "花に亡霊".into(), by: "ヨルシカ".into(), art: None }],
            hours: Some(1874.0),
            plays: Some(142_819),
            streak: Some(1101),
            ..probe::rich_card(1101)
        };
        vec![
            ("full", "Kay", Card { span: Span::Week, ..probe::rich_card(12) }),
            ("long", "Nguyễn Thị Minh Anh \u{2661} 東京の夜 and Many More Words", long),
            ("sparse", "Kay", Card { span: Span::Week, today, plays: Some(1), hours: Some(0.1), ..Default::default() }),
            ("empty", "Kay", Card { span: Span::Week, today, ..Default::default() }),
        ]
    }

    #[test]
    fn every_shape_in_every_skin_writes_nothing_over_anything_out_of_the_card_or_too_small() {
        let skins: Vec<Skin> = std::iter::once(Skin::Now).chain(SKINS.iter().map(|n| Skin::Theme(n))).collect();
        for format in [Format::Portrait, Format::Wide, Format::Story] {
            for skin in &skins {
                for (what, name, card) in cards() {
                    let at = format!("{format:?} {} {what}", skin.label());
                    let (room, texts) = drawn(&card, name, format, skin);
                    let as_guard: Vec<crate::poster::guard::Text> = texts.iter().map(|t| crate::poster::guard::Text { text: t.text.clone(), rect: t.rect }).collect();
                    let over = crate::poster::guard::overlaps(&as_guard);
                    assert!(over.is_empty(), "{at}: {over:#?}");
                    for t in &texts {
                        assert!(room.expand(0.5).contains_rect(t.laid), "{at}: {:?} laid at {:?} is out of the card {room:?}", t.text, t.laid);
                        // (An icon is no word: a cover's stand-in, in the icons' own letters.)
                        let icon = t.text.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c));
                        assert!(icon || t.size >= format.least_text() - 0.01, "{at}: {:?} is {} points, under {}", t.text, t.size, format.least_text());
                    }
                    // Its title and its foot are always there, whole.
                    let title = card.title();
                    assert!(texts.iter().any(|t| t.text == title && t.whole), "{at}: no whole {title:?} among {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
                    assert!(texts.iter().any(|t| t.text == "noobify.xyz" && t.whole), "{at}");
                    if what == "full" {
                        // What matters most is never what is left out.
                        for said in ["day streak", "Night Owl"] {
                            assert!(texts.iter().any(|t| t.text == said && t.whole) || format == Format::Wide && said == "Night Owl", "{at}: {said:?} isn't whole among {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
                        }
                    }
                    if what == "sparse" || what == "empty" {
                        for never in ["Night Owl", "Played from", "Your sound", "On repeat", "0%"] {
                            assert!(!texts.iter().any(|t| t.text.contains(never)), "{at}: {never}");
                        }
                    }
                }
            }
        }
    }

    /// Whatever their listening makes them, it is written whole (never "Round the C…"),
    /// and a post's shape and a story's keep their top artists; a story and a wide one
    /// their top songs (a post's has no room for them beside its rhythm at a size a
    /// phone reads). Since when they listen is said whole.
    #[test]
    fn every_personality_is_written_whole_and_the_tops_stay() {
        for who in [Personality::NightOwl, Personality::EarlyBird, Personality::Daytime, Personality::Evening, Personality::AllDay] {
            // (Since the longest month there is.)
            let mut card = Card { span: Span::Week, since: Some(crate::stats::from_civil(2024, 9, 1)), ..probe::rich_card(12) };
            card.rich.rhythm.as_mut().unwrap().who = who;
            for format in [Format::Portrait, Format::Story, Format::Wide] {
                let (_, texts) = drawn(&card, "Kay", format, &Skin::Theme("Midnight"));
                let said: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
                let tops: &[&str] = match format {
                    Format::Story => &["Top artists", "Top songs"],
                    Format::Wide => &["Top songs"],
                    _ => &["Top artists"],
                };
                assert!(texts.iter().any(|t| t.text.ends_with("ince September 2024") && t.whole), "{format:?}: since when isn't whole among {said:?}");
                for whole in std::iter::once(who.name()).chain(tops.iter().copied()) {
                    assert!(texts.iter().any(|t| t.text == whole && t.whole), "{format:?} {}: {whole:?} isn't whole among {said:?}", who.name());
                }
            }
        }
    }

    /// Each top artist's name sits right under its own picture, centred on it, and the
    /// row keeps clear of the line over the foot.
    #[test]
    fn each_artist_name_is_centred_under_its_picture() {
        let mut card = Card { span: Span::Week, ..probe::rich_card(12) };
        card.artists = vec![probe_pick("Frank Ocean"), probe_pick("Tame Impala"), probe_pick("SZA")];
        for skin in [Skin::Theme("Midnight"), Skin::Theme("Nord")] {
            for format in [Format::Portrait, Format::Story] {
                for span in [Span::Week, Span::Year] {
                    let card = Card { span, ..card.clone() };
                    let _lent = skin.palette().map(crate::theme::lend);
                    let size = format.points().unwrap();
                    let room = Rect::from_min_size(pos2(crate::poster::FRAME, crate::poster::FRAME), size - vec2(2.0, 2.0) * crate::poster::FRAME);
                    let shapes = probe::shapes(size, |ui| {
                        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)));
                        inner.set_clip_rect(room);
                        poster_fixed(&mut inner, "Kay", None, &card, format);
                    });
                    // The faces: round squares, a picture's size.
                    let faces: Vec<Rect> = probe::leaves(&shapes)
                        .into_iter()
                        .filter_map(|(s, _)| match s {
                            Shape::Rect(r) if r.rect.width() >= 60.0 && (r.rect.width() - r.rect.height()).abs() < 1.0 && f32::from(r.corner_radius.nw) >= r.rect.width() / 2.0 - 2.0 => Some(r.rect),
                            _ => None,
                        })
                        .filter(|r| r.top() > room.top() + 300.0)
                        .collect();
                    let texts = probe::texts(&shapes);
                    let line = probe::leaves(&shapes)
                        .into_iter()
                        .filter_map(|(s, _)| match s {
                            Shape::LineSegment { points, .. } if (points[0].y - points[1].y).abs() < 0.5 && (points[1].x - points[0].x).abs() > room.width() * 0.5 => Some(points[0].y),
                            _ => None,
                        })
                        .fold(f32::NEG_INFINITY, f32::max);
                    for a in &card.artists {
                        let t = texts.iter().find(|t| t.text == a.name).unwrap_or_else(|| panic!("{format:?}: no {:?}", a.name));
                        assert!(t.whole, "{format:?}: {:?} is cut", a.name);
                        let face = faces.iter().filter(|f| f.bottom() <= t.rect.top() + 1.0).min_by(|x, y| (x.center().x - t.rect.center().x).abs().total_cmp(&(y.center().x - t.rect.center().x).abs())).unwrap_or_else(|| panic!("{format:?}: no face over {:?} among {faces:?}", a.name));
                        let off = t.rect.center().x - face.center().x;
                        assert!(off.abs() <= 1.0, "{format:?} {span:?}: {:?} sits {off:.1} off its picture's middle", a.name);
                        assert!(line - t.rect.bottom() >= 20.0, "{format:?} {span:?}: {:?} is {:.1} over the foot's line", a.name, line - t.rect.bottom());
                    }
                }
            }
        }
    }

    /// A long song title is written whole in every shape: on two lines where one has no
    /// room for it, never cut.
    #[test]
    fn a_long_song_title_is_written_whole_in_every_shape() {
        let mut card = Card { span: Span::Week, ..probe::rich_card(12) };
        card.songs = vec![
            Pick { name: "The Less I Know the Better".into(), by: "Tame Impala".into(), art: None },
            Pick { name: "Everything In Its Right Place (Live)".into(), by: "Radiohead".into(), art: None },
            Pick { name: "Snooze".into(), by: "SZA".into(), art: None },
        ];
        for skin in [Skin::Theme("Midnight"), Skin::Theme("Nord")] {
            for format in [Format::Portrait, Format::Story, Format::Wide] {
                let (_, texts) = drawn(&card, "Kay", format, &skin);
                let said: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
                for title in ["The Less I Know the Better", "Everything In Its Right Place (Live)"] {
                    if format == Format::Portrait {
                        continue; // (A post's shape has no songs: see the tops test.)
                    }
                    assert!(texts.iter().any(|t| t.text == title && t.whole), "{format:?}: {title:?} isn't whole among {said:?}");
                }
            }
        }
    }

    fn probe_pick(name: &str) -> Pick {
        Pick { name: name.into(), by: String::new(), art: None }
    }

    /// A part that doesn't fit is left out whole, the least wanted first, and the room
    /// left over is shared between the rest.
    #[test]
    fn a_part_that_does_not_fit_is_left_out_whole() {
        let part = |tall: f32, keep: u8| Part { tall, keep, draw: Box::new(|_, _| {}) };
        let kept = placed(vec![part(100.0, 9), part(100.0, 3), part(100.0, 6), part(100.0, 3)], 330.0, 10.0);
        assert_eq!(kept.iter().map(|(p, _)| p.keep).collect::<Vec<_>>(), [9, 3, 6]);
        assert_eq!(kept.iter().map(|(_, top)| *top).collect::<Vec<_>>(), [0.0, 115.0, 230.0]);
        assert!(placed(vec![part(500.0, 9)], 300.0, 10.0).is_empty());
    }
}
