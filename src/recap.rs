//! The recap of a listening party, shown as this noobify's time in it ends (see
//! `party_log`): how long, how many songs and people, who picked the most, its top
//! artist, its first and last song, and each one's picks; with its mix to save as a
//! playlist, and the party's invite while it is still on. The last few are kept, in
//! the party's view under "Past parties".

use crate::party_log;
use crate::theme;
use crate::views::{cover, font_in, pill, text_in};
use crate::{App, Edit, Kind};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

const WIDTH: f32 = 460.0;

impl App {
    /// The recap card, in the middle of the window over it dimmed, while there is one
    /// to show.
    pub(crate) fn recap_ui(&mut self, ctx: &egui::Context) {
        let Some(r) = party_log::showing() else { return };
        let p = theme::pal();
        let s = &r.stretch;
        let id = r.id();
        let (mix, left) = s.mix();
        let (mut close, mut save) = (false, false);
        let frame = egui::Frame::new()
            .fill(p.bg.to_opaque())
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(14.0)
            .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(110) })
            .inner_margin(egui::Margin::same(18));
        let shown = egui::Modal::new(egui::Id::unique("party-recap")).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(WIDTH);
            // The party's mark and what it was: with whom, and when.
            let (head, _) = ui.allocate_exact_size(vec2(WIDTH, 40.0), Sense::hover());
            let mark = pos2(head.left() + 18.0, head.center().y);
            ui.painter().circle_filled(mark, 18.0, p.accent.gamma_multiply(0.2));
            crate::views::icon_at(ui, mark, "\u{f0c0}", 15.0, p.accent);
            let words = Rect::from_min_max(pos2(mark.x + 30.0, head.top()), head.max);
            let mid = head.center().y;
            let title = r.name.clone().unwrap_or_else(|| "Party recap".to_owned());
            font_in(ui, Rect::from_min_max(pos2(words.left(), mid - 20.0), pos2(words.right(), mid)), &title, FontId::new(17.0, theme::bold()), p.text);
            let with = party_log::with_names(&s.others()).map_or_else(String::new, |n| format!("With {n} \u{b7} "));
            let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), crate::stats::day_of(crate::now_secs()));
            text_in(ui, Rect::from_min_max(pos2(words.left(), mid + 1.0), pos2(words.right(), mid + 19.0)), &format!("{with}{day}"), 12.5, p.dim);
            ui.add_space(14.0);

            // The four figures in a row, as the Stats page has them.
            let picks = s.picks();
            let most = picks.first().filter(|(_, n)| *n > 0 && picks.get(1).is_none_or(|(_, m)| m < n));
            let songs = s.plays.len();
            let people = s.people_count();
            let figures = [
                (crate::stats::length(s.length()), "together".to_owned()),
                (songs.to_string(), if songs == 1 { "song" } else { "songs" }.to_owned()),
                (people.to_string(), if people == 1 { "person" } else { "people" }.to_owned()),
                most.map_or(("\u{2014}".to_owned(), "picked the most".to_owned()), |(name, _)| (name.clone(), "picked the most".to_owned())),
            ];
            figures_row(ui, &figures);
            ui.add_space(12.0);

            // The top artist, and the songs it began and ended with.
            if let Some((artist, n)) = s.top_artist() {
                line(ui, "Top artist", &artist, &format!("{n} song{}", if n == 1 { "" } else { "s" }));
            }
            if let (Some(first), Some(last)) = (s.plays.first(), s.plays.last()) {
                song_line(ui, "First", &first.track, &s.name_of(&first.by));
                if s.plays.len() > 1 {
                    song_line(ui, "Last", &last.track, &s.name_of(&last.by));
                }
            }

            // Each one's picks, as bars: the most the longest.
            if !picks.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("Picks").size(12.0).color(p.dim));
                ui.add_space(4.0);
                let top = picks[0].1.max(1) as f32;
                for (name, n) in picks.iter().take(10) {
                    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 22.0), Sense::hover());
                    let name_w = 110.0;
                    text_in(ui, Rect::from_min_size(row.min, vec2(name_w - 8.0, row.height())), name, 13.0, p.text);
                    let track = Rect::from_min_max(pos2(row.left() + name_w, row.center().y - 3.0), pos2(row.right() - 34.0, row.center().y + 3.0));
                    ui.painter().rect_filled(track, 3.0, p.hover);
                    let fill = Rect::from_min_size(track.min, vec2((track.width() * *n as f32 / top).max(6.0), track.height()));
                    ui.painter().rect_filled(fill, 3.0, if name == "You" { p.accent2 } else { p.accent });
                    ui.painter().text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, n.to_string(), FontId::monospace(12.0), p.dim);
                }
            }

            if left > 0 {
                ui.add_space(8.0);
                let words = if left == 1 { "1 song from someone's own files had no copy here, so the mix leaves it out.".to_owned() } else { format!("{left} songs from others' own files had no copy here, so the mix leaves them out.") };
                ui.label(RichText::new(words).size(12.0).color(p.dim));
            }

            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if r.saved {
                    ui.label(RichText::new("Mix saved to your library").size(12.5).color(p.dim));
                } else if mix.is_empty() {
                    ui.label(RichText::new("Nothing played long enough for a mix").size(12.5).color(p.dim));
                } else {
                    let hint = format!("A playlist of the {} song{} heard, in the order they played: \"{}\"", mix.len(), if mix.len() == 1 { "" } else { "s" }, r.mix_name());
                    save = pill(ui, "Save the party's mix", true, &hint);
                }
                if let Some(link) = party_log::link(id)
                    && pill(ui, "Copy party link", false, "The party is still on: copy its invite to come back (the host lets you in)")
                {
                    ui.ctx().copy_text(link);
                    self.toast = Some((std::time::Instant::now(), "Party link copied".to_owned()));
                }
                close |= pill(ui, "Close", false, "Close the recap. It stays under Past parties in the party's view\tEsc");
            });
        });
        close |= shown.should_close();
        if save {
            self.edit(ctx, Edit::Create(r.mix_name(), mix));
            party_log::saved(id);
        }
        if close {
            party_log::show(None);
        }
    }

    /// Under "Start a party" in the party's view: the last few parties, each opening
    /// its recap again.
    pub(crate) fn past_parties_ui(&mut self, ui: &mut Ui) {
        let past = party_log::past();
        if past.is_empty() {
            return;
        }
        let p = theme::pal();
        ui.add_space(18.0);
        ui.label(RichText::new("Past parties").strong().family(theme::bold()).size(14.0));
        ui.add_space(4.0);
        let today = crate::stats::day_of(crate::now_secs());
        for r in &past {
            let s = &r.stretch;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if r.saved { "See its recap" } else { "See its recap: its mix isn't saved yet" });
            if resp.hovered() {
                ui.painter().rect_filled(rect, 8.0, p.hover);
            }
            let mark = Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(32.0, 32.0));
            ui.painter().circle_filled(mark.center(), 16.0, p.accent.gamma_multiply(0.2));
            crate::views::icon_at(ui, mark.center(), "\u{f0c0}", 13.0, p.accent);
            // A mix still to save: a dot on the mark, as something new waits.
            if !r.saved && !s.mix().0.is_empty() {
                let dot = mark.right_top() + vec2(-3.0, 3.0);
                ui.painter().circle_filled(dot, 4.5, p.bg.to_opaque());
                ui.painter().circle_filled(dot, 3.0, p.accent2);
            }
            let left = mark.right() + 10.0;
            let mid = rect.center().y;
            let who = r.name.clone().or_else(|| party_log::with_names(&s.others()).map(|n| format!("With {n}"))).unwrap_or_else(|| "A listening party".to_owned());
            font_in(ui, Rect::from_min_max(pos2(left, mid - 17.0), pos2(rect.right() - 6.0, mid - 1.0)), &who, FontId::new(14.0, theme::bold()), p.text);
            let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), today);
            let n = s.plays.len();
            let sub = format!("{day} \u{b7} {n} song{} \u{b7} {}", if n == 1 { "" } else { "s" }, crate::stats::length(s.length()));
            text_in(ui, Rect::from_min_max(pos2(left, mid + 1.0), pos2(rect.right() - 6.0, mid + 17.0)), &sub, 12.0, p.dim);
            if resp.clicked() {
                party_log::show(Some(r.id()));
            }
        }
    }
}

/// Figures side by side, each its value over what it counts, a hairline between them.
fn figures_row(ui: &mut Ui, figures: &[(String, String)]) {
    let p = theme::pal();
    let (area, _) = ui.allocate_exact_size(vec2(WIDTH, 62.0), Sense::hover());
    ui.painter().rect_filled(area, 10.0, p.hover.gamma_multiply(0.55));
    // Each as wide as its words need, and what is left shared out evenly: a length
    // ("1 h 23 min") or a name needs more than a count.
    let big = FontId::new(18.0, theme::bold());
    let needs: Vec<f32> = figures.iter().map(|(figure, what)| {
        let a = ui.painter().layout_no_wrap(figure.clone(), big.clone(), p.text).size().x;
        let b = ui.painter().layout_no_wrap(what.clone(), FontId::proportional(11.5), p.dim).size().x;
        a.max(b) + 24.0
    }).collect();
    let spare = (area.width() - needs.iter().sum::<f32>()) / figures.len() as f32;
    let widths: Vec<f32> = match spare {
        s if s >= 0.0 => needs.iter().map(|n| n + s).collect(),
        _ => vec![area.width() / figures.len() as f32; figures.len()],
    };
    let mut x = area.left();
    for (i, (figure, what)) in figures.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(x, area.top()), vec2(widths[i], area.height()));
        x += widths[i];
        if i > 0 {
            ui.painter().vline(cell.left(), cell.y_range().shrink(12.0), Stroke::new(1.0, p.border));
        }
        let inner = cell.shrink2(vec2(12.0, 11.0));
        font_in(ui, inner.with_max_y(inner.top() + 22.0), figure, big.clone(), p.text);
        text_in(ui, Rect::from_min_max(pos2(inner.left(), inner.bottom() - 15.0), inner.max), what, 11.5, p.dim);
    }
}

/// A line of the recap: what it is on the left, quiet, then the thing, then a note.
fn line(ui: &mut Ui, label: &str, thing: &str, note: &str) {
    let p = theme::pal();
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 26.0), Sense::hover());
    text_in(ui, Rect::from_min_size(row.min, vec2(88.0, row.height())), label, 12.0, p.dim);
    let note_w = ui.painter().layout_no_wrap(note.to_owned(), FontId::proportional(12.0), p.dim).size().x;
    font_in(ui, Rect::from_min_max(pos2(row.left() + 88.0, row.top()), pos2(row.right() - note_w - 8.0, row.bottom())), thing, FontId::new(13.5, theme::bold()), p.text);
    ui.painter().text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, note, FontId::proportional(12.0), p.dim);
}

/// A song of the recap, with its cover, and who picked it.
fn song_line(ui: &mut Ui, label: &str, t: &crate::api::Track, by: &str) {
    let p = theme::pal();
    let by = if by == "You" { "you" } else { by };
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 40.0), Sense::hover());
    text_in(ui, Rect::from_min_size(row.min, vec2(88.0, row.height())), label, 12.0, p.dim);
    let art = Rect::from_min_size(pos2(row.left() + 88.0, row.center().y - 16.0), vec2(32.0, 32.0));
    // (A file's own cover is a file of someone's PC: only covers from the web are shown.)
    let web = t.art.as_deref().filter(|a| a.starts_with("http"));
    cover(ui, art, web, 5.0, &t.name, Kind::Album);
    let words = Rect::from_min_max(pos2(art.right() + 10.0, row.top()), row.max);
    let mid = row.center().y;
    font_in(ui, Rect::from_min_max(pos2(words.left(), mid - 17.0), pos2(words.right(), mid - 1.0)), &t.name, FontId::new(13.5, theme::bold()), p.text);
    let sub = if t.artists.is_empty() { format!("picked by {by}") } else { format!("{} \u{b7} picked by {by}", t.artists) };
    text_in(ui, Rect::from_min_max(pos2(words.left(), mid + 1.0), pos2(words.right(), mid + 17.0)), &sub, 12.0, p.dim);
}
