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
    /// The span's listening: hours, and songs played.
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
    /// The last 30 days, today among them.
    #[default]
    Month,
    AllTime,
}

impl Span {
    /// As the card's heading over its figures says it.
    pub fn label(self) -> &'static str {
        match self {
            Span::Month => "This month (30d)",
            Span::AllTime => "All-Time",
        }
    }
}

impl Card {
    /// Whether there is nothing on it: they show nothing, or have listened to nothing.
    pub fn is_empty(&self) -> bool {
        *self == Card { span: self.span, ..Card::default() }
    }
}

/// Whose card it is: their name and picture, as the party knows them.
pub struct Who<'a> {
    pub name: &'a str,
    pub pic: Option<&'a std::sync::Arc<Vec<u8>>>,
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
    /// On one's own card (see `controls`): the span it covers picked.
    Span(Span),
    /// On one's own card: its picture, copied or saved (see `poster`).
    Picture(crate::poster::Want),
}

/// The month a day (since 1970) is in, in words: "March 2024".
pub fn month_name(day: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, _) = crate::stats::civil(day);
    format!("{} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])
}

/// Hours as the card says them: "12.4 h", "36 h".
fn hours(h: f64) -> String {
    if h < 10.0 { format!("{h:.1} h") } else { format!("{} h", h.round() as u64) }
}

/// The card, as wide as `ui` has room for (it reads best from 300 points to 380).
/// Whatever was clicked on it, if anything.
pub fn show(ui: &mut Ui, who: &Who, body: &Body) -> Option<Did> {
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
                match body {
                    Body::Card(card) => did = figures_and_tops(ui, card),
                    Body::Asking => {
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
                        egui::Spinner::new().size(20.0).color(p.dim).paint_at(ui, Rect::from_center_size(rect.center() - vec2(0.0, 10.0), vec2(20.0, 20.0)));
                        ui.painter().text(rect.center() + vec2(0.0, 20.0), Align2::CENTER_CENTER, format!("Asking {}'s noobify…", who.name), FontId::proportional(12.5), p.dim);
                        ui.ctx().request_repaint();
                    }
                    Body::Note { icon, title, sub, button } => {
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

/// How tall the name's part of the card is, below its padding.
const HEADER: f32 = 46.0;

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
    ui.add_space(16.0);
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

/// The month's figures in a row of tiles, then the tops. What was clicked, if anything.
fn figures_and_tops(ui: &mut Ui, card: &Card) -> Option<Did> {
    let p = pal();
    if card.is_empty() || *card == (Card { since: card.since, span: card.span, ..Default::default() }) {
        let sub = if card.span == Span::AllTime { "No listening they share yet" } else { "No listening they share this month" };
        note(ui, "\u{f001}", "Nothing to show yet", sub, None);
        return None;
    }
    let mut figures: Vec<(&str, &str, String)> = Vec::new();
    if let Some(h) = card.hours {
        figures.push(("\u{f017}", "Listened", hours(h)));
    }
    if let Some(n) = card.plays {
        figures.push(("\u{f001}", "Songs", n.to_string()));
    }
    if card.hours.is_some() || card.plays.is_some() {
        label(ui, card.span.label());
    }
    if let Some(n) = card.streak {
        figures.push(("\u{f06d}", "Streak", if n == 1 { "1 day".to_owned() } else { format!("{n} days") }));
    }
    if !figures.is_empty() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let gap = 8.0;
        let w = (row.width() - gap * (figures.len() - 1) as f32) / figures.len() as f32;
        for (i, (icon, label, value)) in figures.iter().enumerate() {
            let tile = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, row.height()));
            ui.painter().rect_filled(tile, 10.0, p.hover.gamma_multiply(0.55));
            let inner = tile.shrink2(vec2(10.0, 9.0));
            icon_at(ui, pos2(inner.left() + 5.0, inner.top() + 6.0), icon, 10.5, p.accent);
            text_in(ui, Rect::from_min_max(pos2(inner.left() + 15.0, inner.top() - 1.0), pos2(inner.right(), inner.top() + 13.0)), label, 11.0, p.dim);
            font_in(ui, Rect::from_min_max(pos2(inner.left(), inner.top() + 16.0), inner.max), value, FontId::new(16.0, theme::bold()), p.text);
        }
        ui.add_space(4.0);
    }
    let mut did = None;
    if !card.artists.is_empty() {
        label(ui, "Top artists");
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 0.0), Sense::hover());
        let gap = 10.0;
        let side = ((row.width() - 2.0 * gap) / 3.0).min(84.0).floor();
        let (area, _) = ui.allocate_exact_size(vec2(row.width(), side + 22.0), Sense::hover());
        for (i, a) in card.artists.iter().take(3).enumerate() {
            let cell = Rect::from_min_size(area.min + vec2(i as f32 * (side + gap), 0.0), vec2(side, side + 22.0));
            let resp = ui.interact(cell, ui.scope_id().with(("card-artist", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&a.name);
            let art = Rect::from_min_size(cell.min, vec2(side, side)).shrink(if resp.hovered() { 0.0 } else { 2.0 });
            cover(ui, art, a.art.as_deref(), side / 2.0, &a.name, Kind::Artist);
            rank(ui, art.left_top() + vec2(side * 0.15, side * 0.15), i);
            let words = Rect::from_min_size(pos2(cell.left(), cell.top() + side + 4.0), vec2(side, 18.0));
            let galley = ui.painter().layout_no_wrap(a.name.clone(), FontId::proportional(12.5), p.text);
            if galley.size().x <= side {
                ui.painter().galley(pos2(words.center().x - galley.size().x / 2.0, words.top()), galley, p.text);
            } else {
                text_in(ui, words, &a.name, 12.5, p.text);
            }
            if resp.clicked() {
                did = Some(Did::Go(artist_nav(&a.name)));
            }
        }
        ui.add_space(4.0);
    }
    if !card.songs.is_empty() {
        label(ui, "Top songs");
        for (i, s) in card.songs.iter().take(3).enumerate() {
            if line(ui, s, Some(i), Kind::Album, 36.0) {
                did = Some(Did::Play(song_of(s)));
            }
        }
        ui.add_space(4.0);
    }
    if let Some(album) = &card.album {
        label(ui, "Top album");
        if line(ui, album, None, Kind::Album, 44.0) {
            did = Some(Did::Album(album.by.clone(), album.name.clone()));
        }
        ui.add_space(4.0);
    }
    if let Some(list) = &card.list {
        label(ui, "Showcased playlist");
        let shown = Pick { by: if list.by.is_empty() { "Playlist".to_owned() } else { list.by.clone() }, ..list.clone() };
        if line(ui, &shown, None, Kind::Playlist, 44.0) {
            did = Some(Did::Go(Nav::Search(list.name.clone())));
        }
    }
    did
}

/// A small heading over a part of the card.
fn label(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    font_in(ui, Rect::from_min_max(pos2(rect.left(), rect.top() + 8.0), rect.max), text, FontId::new(12.0, theme::bold()), pal().dim);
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
        left += 18.0;
    }
    let art = Rect::from_min_size(pos2(left, row.center().y - side / 2.0), vec2(side, side));
    cover(ui, art, pick.art.as_deref(), 6.0, &pick.name, kind);
    let words = Rect::from_min_max(pos2(art.right() + 10.0, art.top()), pos2(row.right(), art.bottom()));
    if pick.by.is_empty() {
        text_in(ui, words, &pick.name, 13.5, p.text);
    } else {
        text_in(ui, words.with_max_y(words.center().y + 1.0), &pick.name, 13.5, p.text);
        text_in(ui, words.with_min_y(words.center().y + 1.0), &pick.by, 11.5, p.dim);
    }
    resp.clicked()
}

// ---- One's own card: its span, and its picture ----

/// Under one's own card: the span it covers ("This month (30d)" or "All-Time"), and its
/// picture copied or saved (`making`: one being made; `copied`: one just was). What was
/// pressed, if anything.
pub fn controls(ui: &mut Ui, span: Span, making: Option<crate::poster::Want>, copied: bool) -> Option<Did> {
    use crate::poster::Want;
    let mut did = None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for s in [Span::Month, Span::AllTime] {
            if crate::views::chip(ui, s.label(), span == s) && span != s {
                did = Some(Did::Span(s));
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let busy = making.is_some();
        let copy = match (making, copied) {
            (Some(Want::Copy), _) => "Copying\u{2026}",
            (_, true) => "Copied!",
            _ => "Copy PNG",
        };
        let save = if making == Some(Want::Save) { "Saving\u{2026}" } else { "Save PNG" };
        if crate::views::pill_enabled(ui, copy, true, !busy, "Copy your stats card as a picture, to paste to friends", "Making the picture\u{2026}").clicked() {
            did = Some(Did::Picture(Want::Copy));
        }
        if crate::views::pill_enabled(ui, save, false, !busy, "Save your stats card as a PNG file", "Making the picture\u{2026}").clicked() {
            did = Some(Did::Picture(Want::Save));
        }
    });
    did
}

/// The card as a picture (see `poster`), `poster::CARD` points wide: the same card,
/// laid out for a picture passed around. Its owner's face large over a wash of their
/// covers, the span's figures large with their digits lined up, their top artist in
/// the spotlight beside the songs and the album, and the noobify.xyz at its foot.
pub fn picture(name: String, pic: Option<std::sync::Arc<Vec<u8>>>, card: Card) -> crate::poster::Draw {
    Box::new(move |ui: &mut Ui| poster(ui, &name, pic.as_ref(), &card))
}

fn poster(ui: &mut Ui, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>, card: &Card) {
    use crate::poster::{figure, inks};
    use crate::views::line_in;
    let p = pal();
    let [ink, quiet] = inks();
    let accent = crate::poster::readable(p.accent, p.bg.to_opaque(), crate::poster::MIN_CONTRAST);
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
    let words = Rect::from_min_max(pos2(mark.right() + 18.0, head.top()), pos2(tag.left() - 12.0, head.bottom()));
    line_in(ui, words.with_max_y(head.center().y + 4.0), name, FontId::new(30.0, theme::bold()), ink);
    let since = card.since.map(|d| format!("Listening since {}", month_name(d))).unwrap_or_else(|| "Listening stats".to_owned());
    line_in(ui, words.with_min_y(head.center().y + 6.0), &since, FontId::proportional(15.0), quiet);
    at(ui, 22.0);

    let empty = card.is_empty() || *card == (Card { since: card.since, span: card.span, ..Default::default() });
    if empty {
        let well = at(ui, 120.0);
        ui.painter().rect_filled(well, 14.0, p.hover.gamma_multiply(0.55));
        let sub = if card.span == Span::AllTime { "No listening shared yet" } else { "No listening shared this month" };
        ui.painter().text(well.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, "Nothing to show yet", FontId::new(20.0, theme::bold()), ink);
        ui.painter().text(well.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, sub, FontId::proportional(14.0), quiet);
        at(ui, 24.0);
    }

    // The figures, large.
    let mut figures: Vec<(&str, String, &str)> = Vec::new();
    if let Some(h) = card.hours {
        let (n, unit) = if h < 10.0 { (format!("{h:.1}"), "hours listened") } else { (thousands(h.round() as u64), "hours listened") };
        figures.push(("\u{f017}", n, unit));
    }
    if let Some(n) = card.plays {
        figures.push(("\u{f001}", thousands(n), if n == 1 { "song played" } else { "songs played" }));
    }
    if let Some(n) = card.streak {
        figures.push(("\u{f06d}", thousands(n as u64), if n == 1 { "day streak" } else { "days streak" }));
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
            figure(ui, pos2(inside.left(), inside.top() + 20.0), Align2::LEFT_TOP, value, FontId::new(36.0, theme::bold()), ink);
            line_in(ui, Rect::from_min_max(pos2(inside.left() + 20.0, inside.top()), pos2(inside.right(), inside.top() + 16.0)), unit, FontId::proportional(13.0), quiet);
        }
        at(ui, 24.0);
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
        let big = 168.0;
        let first = &card.artists[0];
        let spot = Rect::from_min_size(row.min, vec2(big, big));
        ui.painter().circle_filled(spot.center(), big / 2.0 + 5.0, accent.gamma_multiply(0.35));
        cover(ui, spot, first.art.as_deref(), big / 2.0, &first.name, Kind::Artist);
        rank(ui, spot.left_top() + vec2(big * 0.15, big * 0.15), 0);
        line_in(ui, Rect::from_min_size(pos2(row.left(), spot.bottom() + 8.0), vec2(big, 24.0)), &first.name, FontId::new(17.0, theme::bold()), ink);
        let small: f32 = 96.0;
        let left = row.left() + big + 28.0;
        let room = row.right() - left;
        for (i, a) in card.artists.iter().enumerate().skip(1).take(2) {
            let x = left + (i - 1) as f32 * (small + 20.0).min(room / 2.0);
            let art = Rect::from_min_size(pos2(x, row.top() + 30.0), vec2(small, small));
            cover(ui, art, a.art.as_deref(), small / 2.0, &a.name, Kind::Artist);
            rank(ui, art.left_top() + vec2(small * 0.15, small * 0.15), i);
            line_in(ui, Rect::from_min_size(pos2(x, art.bottom() + 8.0), vec2(small + 8.0, 20.0)), &a.name, FontId::proportional(14.0), ink);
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

/// A count as the card's picture says it: "1,284".
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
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
}
