//! The recap of a listening party, shown as this noobify's time in it ends (see
//! `party_log`), and again from "Past parties" in the party's view: a party's own
//! Wrapped. Its card (the part that copies as a picture) has who was there and when,
//! the figures, the night in chapters (where its sound changed, from its songs' genres)
//! over a bar of its time, everyone's time in it, picks and reactions, the sound of the
//! night, its favourites and the songs it opened and closed with (see
//! `Stretch::night`); under it, every song in the order it played, and the party's mix,
//! which opens as a list of its own to play, download or save.
//!
//! Everything on it is of this PC alone: the recap is kept here and nowhere else.

use crate::party_log::{self, Night, Person, Recap, Stretch};
use crate::theme::{self, pal};
use crate::views::{cover, face, font_in, icon_at, pill, text_in};
use crate::{App, Kind, Nav, Page};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// How wide the recap is at most, and its padding.
const WIDEST: f32 = 640.0;
const PAD: f32 = 24.0;
/// How tall its footer (the buttons under the scrolling part) is.
const FOOTER: f32 = 58.0;

/// Where the party's mix opens as a list: `party-mix:<recap id>` (see `mix_page`).
const MIX: &str = "party-mix:";

pub(crate) fn mix_link(id: u64) -> String {
    format!("{MIX}{id}")
}

/// The recap a mix link is of.
pub(crate) fn mix_id(link: &str) -> Option<u64> {
    link.strip_prefix(MIX)?.parse().ok()
}

/// The party's mix as a page: its songs as a list to play, shuffle and download, kept
/// in the library whole by "Save to library" (as a playlist opened from a link is).
/// Nothing of it is saved until then.
pub(crate) fn mix_page(link: &str) -> Page {
    let Some(r) = mix_id(link).and_then(|id| party_log::past().into_iter().find(|r| r.id() == id)) else {
        return Page { label: "party mix", title: "Party mix".into(), sub: "This party's recap isn't kept any more: only the last few are".into(), ..Default::default() };
    };
    let (tracks, left) = r.stretch.mix();
    let n = tracks.len();
    let mut sub = format!("{n} song{} heard in the party, in the order they played", if n == 1 { "" } else { "s" });
    if left > 0 {
        sub.push_str(&format!(" \u{b7} {left} from others' own files had no copy here"));
    }
    let art = tracks.iter().find_map(|t| t.art.clone());
    Page { label: "party mix", title: r.mix_name(), sub, art, tracks, keepable: true, ..Default::default() }
}

/// A song's cover as the recap shows it: the room's, when it is on the web (a file's
/// own cover is a file of someone else's PC); else what stands for it here.
fn art_of(play: &party_log::Play) -> Option<String> {
    play.track.art.clone().filter(|a| a.starts_with("http")).or_else(|| play.mix.as_ref().and_then(|t| t.art.clone()))
}

/// Someone's picture: this noobify's own for "You"; else as last seen in the party, or
/// as the party has it now. Read once.
fn picture(s: &Stretch, id: &str) -> Option<Arc<Vec<u8>>> {
    if id == s.me {
        return crate::profile::picture();
    }
    static READ: Mutex<Option<HashMap<(u64, String), Option<Arc<Vec<u8>>>>>> = Mutex::new(None);
    let mut read = READ.lock().unwrap();
    let read = read.get_or_insert_with(HashMap::new);
    if read.len() > 200 {
        read.clear();
    }
    read.entry((s.start, id.to_owned())).or_insert_with(|| s.face(id).map(Arc::new).or_else(|| crate::along::face(id))).clone()
}

/// Someone's mark: their picture, round; else the first letter of their name on a
/// colour of its own, so a party of letters still tells its people apart.
fn mark(ui: &Ui, rect: Rect, s: &Stretch, who: &Person) {
    match picture(s, &who.id) {
        Some(pic) => face(ui, rect, &who.name, Some(&pic)),
        None => {
            let (fill, ink) = mark_colours(&pal(), &who.name);
            ui.painter().circle_filled(rect.center(), rect.width() / 2.0, fill);
            let letter: String = who.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(rect.width() * 0.46, theme::bold()), ink);
        }
    }
}

/// Someone's mark without a picture, on the theme `p`: its fill (the accent for "You",
/// else a colour of their name's own) and the ink of its letter, which reads on it at
/// 4.5:1 at least (it was under that, 3.94:1, on some names' colours).
fn mark_colours(p: &theme::Palette, name: &str) -> (Color32, Color32) {
    let fill = if name == "You" { p.accent.to_opaque() } else { lively(p, theme::tint(name)) };
    (fill, theme::reads_on(theme::on_fill(fill), fill, theme::TEXT_CONTRAST))
}

/// A placeholder's colour made bolder: `tint` is meant to sit quietly behind an icon.
fn lively(p: &theme::Palette, c: Color32) -> Color32 {
    if p.light() { c.lerp_to_gamma(Color32::from_gray(90), 0.25) } else { c.lerp_to_gamma(Color32::WHITE, 0.22) }
}

/// The "+N" disc for the people not shown, on the theme `p`: the theme's hover laid over
/// the card's background (solid, as the card is), and its words held to 4.5:1 on it.
/// (Made solid by itself, Clear's see-through lavender came out pale, and its words
/// read at 2:1.)
fn more_chip(p: &theme::Palette) -> (Color32, Color32) {
    let fill = theme::over(p.hover, p.bg.to_opaque());
    (fill, theme::reads_on(p.text, fill, theme::TEXT_CONTRAST))
}

/// A song's title and, after it in the quieter ink, who it is by, on one line in
/// `rect`: the title first (cut as `views::title_in` cuts it, leaving the artist room
/// where it can), then " · " and the artist in what is left, cut short or left out.
fn song_by(ui: &Ui, rect: Rect, title: &str, by: &str, font: FontId, ink: Color32, by_size: f32, quiet: Color32) {
    let by = by.trim();
    if by.is_empty() {
        crate::views::title_in(ui, rect, title, font, ink);
        return;
    }
    let by_text = format!(" \u{b7} {by}");
    let by_font = FontId::proportional(by_size);
    let (title_w, by_w) = (width_of(ui, title, &font), width_of(ui, &by_text, &by_font));
    let tw = title_w.min((rect.width() - by_w).max(rect.width() * 0.6)).min(rect.width());
    crate::views::title_in(ui, rect.with_max_x(rect.left() + tw), title, font, ink);
    let rest = Rect::from_min_max(pos2(rect.left() + tw, rect.top()), rect.max);
    if rest.width() >= 28.0 {
        font_in(ui, rest, &by_text, by_font, quiet);
    }
}

/// "Jules" for someone, "you" in a sentence.
fn called(who: &Person) -> String {
    if who.name == "You" { "you".to_owned() } else { who.name.clone() }
}

/// Names as a line says them: "Mara", "Mara and Jules", "Mara, Jules and Theo".
fn and_names(people: &[Person]) -> String {
    let names: Vec<String> = people.iter().map(|w| w.name.clone()).collect();
    party_log::with_names(&names).unwrap_or_default()
}

fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    format!("{n} {}", if n == 1 { one } else { many })
}

fn width_of(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
}

// ---- The cover backdrop ----

/// The party's covers as the back of its card's top: a few of them side by side,
/// blurred, pulled towards the theme's background and held where its words read (see
/// `poster::ambient`), made off the UI thread. `None` until made, and for a party with
/// no covers to read.
fn backdrop(ctx: &egui::Context, r: &Recap) -> Option<egui::TextureHandle> {
    crate::poster::ambient_texture(ctx, r.id(), || {
        let mut covers: Vec<String> = Vec::new();
        for play in &r.stretch.plays {
            if let Some(art) = art_of(play).filter(|a| !covers.contains(a)) {
                covers.push(art);
            }
        }
        covers
    })
}

/// The wash at the top of the card: `texture` (the covers) or else `colour`, over
/// `rect`, fading out towards its bottom; its top corners rounded by `round`, as the
/// card's are.
pub(crate) fn wash(rect: Rect, round: f32, texture: Option<egui::TextureId>, colour: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::with_texture(texture.unwrap_or_default());
    // (The covers' middle, as wide as the card: their ends are the blur's edges.)
    let uv_w = (rect.width() / rect.height() / 4.0).min(1.0);
    let vertex = |mesh: &mut egui::Mesh, at: egui::Pos2| {
        let t = ((at.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let k = (1.0 - t).powf(1.3);
        let (uv, color) = match texture {
            Some(_) => {
                let x = (at.x - rect.left()) / rect.width();
                let a = (k * 255.0) as u8;
                (pos2(0.5 - uv_w / 2.0 + uv_w * x, 0.08 + 0.84 * t), Color32::from_rgba_premultiplied(a, a, a, a))
            }
            None => (egui::epaint::WHITE_UV, colour.gamma_multiply(k)),
        };
        mesh.vertices.push(egui::epaint::Vertex { pos: at, uv, color });
        mesh.vertices.len() as u32 - 1
    };
    // The rounded top, as a fan.
    let hub = vertex(&mut mesh, pos2(rect.center().x, rect.top() + round));
    let mut ids: Vec<u32> = Vec::new();
    for (corner, from) in [(pos2(rect.left() + round, rect.top() + round), 180.0f32), (pos2(rect.right() - round, rect.top() + round), 270.0)] {
        for k in 0..=6 {
            let a = (from + 15.0 * k as f32).to_radians();
            ids.push(vertex(&mut mesh, corner + vec2(a.cos(), a.sin()) * round));
        }
    }
    for pair in ids.windows(2) {
        mesh.add_triangle(hub, pair[0], pair[1]);
    }
    let (l, r) = (ids[0], *ids.last().unwrap());
    // Then rows down to the bottom, fading.
    let rows = 8;
    let (mut above_l, mut above_r) = (l, r);
    for i in 1..=rows {
        let y = rect.top() + round + (rect.height() - round) * i as f32 / rows as f32;
        let (bl, br) = (vertex(&mut mesh, pos2(rect.left(), y)), vertex(&mut mesh, pos2(rect.right(), y)));
        if i == 1 {
            mesh.add_triangle(hub, above_l, bl);
            mesh.add_triangle(hub, br, above_r);
            mesh.add_triangle(hub, bl, br);
        } else {
            mesh.add_triangle(above_l, above_r, bl);
            mesh.add_triangle(above_r, br, bl);
        }
        (above_l, above_r) = (bl, br);
    }
    egui::Shape::mesh(mesh)
}

// ---- The card ----

/// What was done on the recap.
#[derive(Clone, Copy, PartialEq)]
enum Did {
    Close,
    /// Play the songs heard from this play on (an index of `Stretch::plays`).
    Play(usize),
    OpenMix,
    CopyImage,
    /// The card's picture, saved as a PNG file where the listener picks.
    SavePicture,
    CopyLink,
    /// The recap shared as a link of its own (see `web_card`), after a preview.
    ShareLink,
}

/// What the recap's picture is called (see `poster`).
const PICTURE: &str = "Recap";

/// The recap for `--poster recap <variant>` (see `poster::golden_start`), as a picture.
pub(crate) fn golden(songs: &[crate::api::Track], variant: &str) -> crate::poster::Draw {
    let how = if ["small", "old", "crowd"].contains(&variant) { variant } else { "rich" };
    let mut r = party_log::demo(songs, if variant == "empty" { "small" } else { how }, crate::now_secs() * 1000);
    let covers = crate::poster::golden_covers(if matches!(variant, "bright" | "dark") { variant } else { "art" });
    if variant != "crowd" && !covers.is_empty() {
        for (i, play) in r.stretch.plays.iter_mut().enumerate() {
            let mut t = play.mix.clone().unwrap_or_else(|| play.track.clone());
            t.art = Some(covers[i % covers.len()].clone());
            play.track.art = None;
            play.mix = Some(t);
        }
    }
    match variant {
        "empty" => {
            r.stretch.plays.clear();
            r.stretch.reactions.clear();
            r.stretch.likes.clear();
            r.stretch.beats.clear();
            r.name = None;
        }
        "unicode" => {
            r.name = Some("東京の夜 \u{1f319} Ünïcødé — a name of 48 letters".chars().take(crate::along::MOST_TITLE).collect());
            r.stretch.host = "Nguyễn Thị Minh Anh \u{2661}".to_owned();
            for (i, (_, name)) in r.stretch.people.iter_mut().enumerate().skip(1) {
                *name = ["Сергей Прокофьев", "宇多田ヒカル", "Ólafur Arnalds", "ヨルシカ", "Ελένη Καραΐνδρου"][i % 5].to_owned();
            }
        }
        _ => r.name = r.name.or_else(|| Some("Friday night mix".to_owned())),
    }
    card_picture(r)
}

/// The recap's card as a picture: drawn whole on the card's own background.
fn card_picture(r: Recap) -> crate::poster::Draw {
    Box::new(move |ui: &mut Ui| {
        let back = ui.painter().add(egui::Shape::Noop);
        let night = night_of(&r);
        Card { r: &r, night: &night, width: crate::poster::CARD, capture: true }.show(ui);
        ui.painter().set(back, egui::Shape::rect_filled(ui.min_rect(), 16.0, pal().bg.to_opaque()));
    })
}

impl App {
    /// The recap, over the window dimmed, while there is one to show.
    pub(crate) fn recap_ui(&mut self, ctx: &egui::Context) {
        let Some(r) = party_log::showing() else { return };
        let p = pal();
        let id = r.id();
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(300.0, WIDEST);
        let tall = (screen.height() - 48.0).max(260.0);
        let saved = r.saved || self.playlists.iter().any(|c| c.name == r.mix_name());
        let night = night_of(&r);
        let link = party_log::link(id);
        // The picture being made (see `poster`), and when it was last copied, for the
        // footer's "Copied!".
        let copying = crate::poster::making(PICTURE).is_some();
        let copied_ago = crate::poster::copied_ago(PICTURE).map(|d| d.as_secs_f64()).filter(|ago| *ago < COPIED_FOR);
        let copy_state = match (crate::poster::making(PICTURE), copied_ago) {
            (Some(crate::poster::Want::Copy), _) => CopyState::Copying,
            (_, Some(_)) => CopyState::Copied,
            _ => CopyState::Idle,
        };
        if let Some(ago) = copied_ago {
            ctx.request_repaint_after_secs((COPIED_FOR - ago) as f32);
        }
        let mut did: Option<Did> = None;

        let frame = egui::Frame::new()
            .fill(p.bg.to_opaque())
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(16.0)
            .shadow(egui::Shadow { offset: [0, 10], blur: 34, spread: 0, color: Color32::from_black_alpha(120) });
        crate::views::opened_by(ctx, egui::Id::unique("party-recap"));
        let modal = egui::Modal::new(egui::Id::unique("party-recap")).frame(frame).backdrop_color(Color32::from_black_alpha(130)).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            // (`--recap-scroll 900`: a test run's shots further down it.)
            static DOWN: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
            let down = *DOWN.get_or_init(|| crate::args::all().skip_while(|a| a != "--recap-scroll").nth(1).and_then(|n| n.parse().ok()).filter(|_| crate::offscreen()));
            let area = egui::ScrollArea::vertical().id_salt(("party-recap", id)).max_height(tall - FOOTER).auto_shrink([false, true]);
            let area = match down {
                Some(y) => area.vertical_scroll_offset(y),
                None => area,
            };
            // Its scroll bar floats over the card's own right padding, inside it: a
            // gutter beside the card would widen the frame past it, two outlines apart.
            let gutter = std::mem::replace(&mut ui.spacing_mut().scroll.floating_allocated_width, 0.0);
            area.show(ui, |ui| {
                ui.spacing_mut().scroll.floating_allocated_width = gutter;
                ui.set_width(width);
                let card = Card { r: &r, night: &night, width, capture: false };
                if let Some(d) = card.show(ui) {
                    did = Some(d);
                }
                if let Some(d) = after_card(ui, &r, width, saved) {
                    did = Some(d);
                }
            });
            // The footer: what can be done with the recap as a whole.
            let (bar, _) = ui.allocate_exact_size(vec2(width, FOOTER), Sense::hover());
            ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0, p.border));
            let inside = bar.shrink2(vec2(PAD - 4.0, 0.0));
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(egui::Layout::right_to_left(egui::Align::Center)));
            row.spacing_mut().item_spacing.x = FOOTER_GAP;
            // Words short enough that the two sides never meet (see `footer_words`).
            let words = footer_words(inside.width(), link.is_some(), copy_state, |w| crate::views::pill_width(&row, w));
            // (While a picture is being made, neither button asks for another.)
            if crate::views::pill_enabled(&mut row, words.copy, true, !copying, "Copy the recap's card as a picture, to paste to friends", "Making the picture\u{2026}").clicked() {
                did = Some(Did::CopyImage);
            }
            if crate::views::pill_enabled(&mut row, words.save, false, !copying, "Save the recap's card as a PNG file", "Making the picture\u{2026}").clicked() {
                did = Some(Did::SavePicture);
            }
            if pill(&mut row, words.share, false, "Share the recap as a page with a link of its own: you see all it shows first. It names nobody but you, and you only if you choose") {
                did = Some(Did::ShareLink);
            }
            if let Some(close) = words.close
                && pill(&mut row, close, false, "Close the recap. It stays under Past parties in the party's view\tEsc")
            {
                did = Some(Did::Close);
            }
            if let Some(words) = words.link {
                let mut left = row.new_child(egui::UiBuilder::new().max_rect(inside).layout(egui::Layout::left_to_right(egui::Align::Center)));
                if pill(&mut left, words, false, "The party is still on: copy its invite to come back (the host lets you in)") {
                    did = Some(Did::CopyLink);
                }
            }
        });
        if modal.should_close() && !copying {
            did = Some(Did::Close);
        }

        match did {
            Some(Did::Close) => party_log::show(None),
            Some(Did::Play(i)) => self.play_party(&r.stretch, i),
            Some(Did::OpenMix) => {
                party_log::show(None);
                self.open(ctx, Nav::YouTube(mix_link(id)));
            }
            Some(want @ (Did::CopyImage | Did::SavePicture)) if !copying => {
                let want = if want == Did::SavePicture { crate::poster::Want::Save } else { crate::poster::Want::Copy };
                crate::poster::ask(PICTURE, "Party recap.png", want, card_picture(r.clone()));
                ctx.request_repaint();
            }
            Some(Did::ShareLink) => {
                let today = crate::stats::day_of(crate::now_secs());
                // (Built once: with their name, only when they chose one, it is the same
                // with "by" besides; see `web_card::with_by`.)
                if let Some(plain) = crate::web_card::recap(&r, None, today) {
                    let named = crate::along::my_chosen_name().and_then(|name| crate::web_card::with_by(&plain, &name).map(|v| (name, v)));
                    crate::web_card::offer(crate::web_card::Kind::Recap, plain, named);
                } else {
                    self.toast = Some((std::time::Instant::now(), "Nothing played in this party yet: there's nothing to share".to_owned()));
                }
            }
            Some(Did::CopyLink) => {
                if let Some(link) = link {
                    ctx.copy_text(link);
                    self.toast = Some((std::time::Instant::now(), "Party link copied".to_owned()));
                }
            }
            _ => {}
        }
    }

    /// Plays the party's songs, as heard here, from play `i` on.
    fn play_party(&mut self, s: &Stretch, i: usize) {
        let Some(player) = &self.player else { return };
        let mut songs = Vec::new();
        let mut at = None;
        for (k, play) in s.plays.iter().enumerate() {
            if let Some(t) = &play.mix {
                if k == i {
                    at = Some(songs.len());
                }
                songs.push(t.clone());
            }
        }
        if let Some(at) = at {
            player.play_tracks(songs, at);
        }
    }

}


/// The recap's card: the part that is copied as a picture.
struct Card<'a> {
    r: &'a Recap,
    night: &'a Night,
    width: f32,
    /// Drawn for its picture: no buttons on it.
    capture: bool,
}

/// What the recap tells of a party's night (see `Stretch::night`), made again every few
/// seconds while it shows: its songs' genres are found in the background, and may come
/// in meanwhile.
fn night_of(r: &Recap) -> Arc<Night> {
    static MADE: Mutex<Option<(u64, std::time::Instant, Arc<Night>)>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap();
    if let Some((id, at, night)) = made.as_ref()
        && *id == r.id()
        && at.elapsed() < std::time::Duration::from_secs(5)
    {
        return night.clone();
    }
    let night = Arc::new(r.stretch.night(&r.genres()));
    *made = Some((r.id(), std::time::Instant::now(), night.clone()));
    night
}

/// The colour of chapter `i` of the night, on its bar: one of four, readable on every
/// theme.
fn chapter_colour(i: usize) -> Color32 {
    const HUES: [f32; 4] = [214.0, 146.0, 32.0, 282.0];
    let h = HUES[i % HUES.len()];
    let [r, g, b] = if pal().light() { theme::hsl(h, 0.55, 0.47) } else { theme::hsl(h, 0.6, 0.62) };
    Color32::from_rgb(r, g, b)
}

/// A time of day, from ms since 1970.
fn clock(ms: u64) -> String {
    crate::stats::time_of_day(ms / 1000)
}

/// A part of the card under its own heading, with room above it. Where the heading's
/// letters stand (its baseline), for what else is written on its line.
fn section(ui: &mut Ui, text: &str) -> f32 {
    ui.add_space(22.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let line = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 8.0));
    let font = FontId::new(14.5, theme::bold());
    font_in(ui, line, text, font.clone(), pal().text.gamma_multiply(0.86));
    // (Its capitals are centred on the line's middle: see `views::text_top`.)
    line.center().y + caps(ui, &font) / 2.0
}

/// How tall `font`'s capitals are.
fn caps(ui: &Ui, font: &FontId) -> f32 {
    let ink = ui.painter().layout_no_wrap("H".to_owned(), font.clone(), Color32::WHITE).mesh_bounds;
    if ink.is_finite() && ink.height() > 0.0 { ink.height() } else { font.size * 0.7 }
}

/// A tile's fill, as the figures have.
fn tile(ui: &Ui, rect: Rect, hovered: bool) {
    ui.painter().rect_filled(rect, 12.0, pal().hover.gamma_multiply(if hovered { 0.9 } else { 0.6 }));
}

/// A small crown, its foot on `foot` (the top of the host's picture).
fn crown(ui: &Ui, foot: egui::Pos2, w: f32) {
    let h = w * 0.62;
    let (l, r, b, t) = (foot.x - w / 2.0, foot.x + w / 2.0, foot.y, foot.y - h);
    let points = vec![pos2(l, b), pos2(l, t + h * 0.15), pos2(l + w * 0.27, t + h * 0.55), pos2(foot.x, t), pos2(r - w * 0.27, t + h * 0.55), pos2(r, t + h * 0.15), pos2(r, b)];
    // (Gold, deep enough on Light to be seen on its paper.)
    let gold = theme::mark(theme::GOLD);
    ui.painter().add(egui::Shape::convex_polygon(points, gold, Stroke::new(1.5, pal().bg.to_opaque())));
}

impl Card<'_> {
    fn show(&self, ui: &mut Ui) -> Option<Did> {
        let p = pal();
        let s = &self.r.stretch;
        let mut did = None;
        let top = ui.cursor().min;
        let inner = self.width - 2.0 * PAD;
        // The covers' wash behind the top, laid first.
        let back = ui.painter().add(egui::Shape::Noop);
        ui.add_space(22.0);
        let body = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.vertical(|ui| {
                    ui.set_width(inner);
                    f(ui);
                });
            });
        };
        body(ui, &mut |ui| {
            if self.hero(ui) {
                did = Some(Did::Close);
            }
            ui.add_space(20.0);
            self.figures(ui);
            self.the_night(ui);
            self.who_was_there(ui);
            self.sound(ui);
            if let Some(d) = self.favourites(ui) {
                did = Some(d);
            }
            self.ends(ui);
            // Whose it is, for a picture passed around: on the picture alone (in the
            // window it sat in the middle of the recap, between the card and the mix).
            if self.capture {
                ui.add_space(16.0);
                let (foot, _) = ui.allocate_exact_size(vec2(inner, 16.0), Sense::hover());
                let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), -1);
                let what = match self.r.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(name) => format!("{name} \u{b7} {day}"),
                    None => format!("Listening party \u{b7} {day}"),
                };
                crate::poster::footer_mark(ui, foot, &what);
            }
        });
        ui.add_space(18.0);
        let card = Rect::from_min_max(top, pos2(top.x + self.width, ui.cursor().min.y));
        // The wash: the party's covers, blurred, fading down the top of the card; or
        // the accent's, as the stats card has, while they are read or if there are none.
        let hero = Rect::from_min_size(card.min, vec2(card.width(), 250.0f32.min(card.height()))).shrink(1.0);
        let covers = backdrop(ui.ctx(), self.r);
        ui.painter().set(back, wash(hero, 15.0, covers.as_ref().map(|t| t.id()), p.accent2.gamma_multiply(0.2)));
        did
    }

    /// The title, the host, the day and the time; the people, the host crowned, and how
    /// long they were together. True when its close button was pressed.
    fn hero(&self, ui: &mut Ui) -> bool {
        let p = pal();
        let s = &self.r.stretch;
        let w = ui.available_width();
        let mut closed = false;
        let (head, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
        // (Over the covers' wash: inks held to read on it, see `poster::ambient`.)
        let [ink, quiet] = crate::poster::inks();
        // A named party's name is its headline.
        let name = self.r.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
        // (Short of its × in the window; its picture has none, and the whole width.)
        let title_end = if self.capture { head.right() } else { head.right() - 40.0 };
        font_in(ui, head.with_max_x(title_end), name.unwrap_or("Party recap"), FontId::new(28.0, theme::bold()), ink);
        if !self.capture {
            let x = Rect::from_center_size(pos2(head.right() - 14.0, head.center().y), vec2(30.0, 30.0));
            // (Through `hover`, which draws "Esc" as a keycap rather than a raw tab.)
            let resp = crate::views::hover(ui.interact(x, ui.scope_id().with("close"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand), "Close\tEsc");
            if resp.hovered() {
                ui.painter().circle_filled(x.center(), 15.0, p.hover);
            }
            icon_at(ui, x.center(), "\u{f00d}", 14.0, if resp.hovered() { p.text } else { p.dim });
            closed = resp.clicked();
        }
        // Whose party, and when: the only place the recap says its times.
        let we_hosted = s.hosted || s.me == crate::along::HOST || (!s.host_id.is_empty() && s.host_id == s.me);
        let host = if we_hosted { "you".to_owned() } else if s.host.is_empty() { "a friend".to_owned() } else { s.host.clone() };
        // Its picture says the date whole, year and all: it is passed around and read on
        // other days ("Thu Dec 10, 2026"). In the window, this year's go without it.
        let today = if self.capture { -1 } else { crate::stats::day_of(crate::now_secs()) };
        let day = crate::stats::weekday_day(crate::stats::day_of(s.start / 1000), today);
        let named = if name.is_some() { "Party recap \u{b7} " } else { "" };
        let (sub, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        text_in(ui, sub, &format!("{named}Hosted by {host} \u{b7} {day} \u{b7} {} \u{2192} {}", clock(s.start), clock(s.end())), 13.5, quiet);
        ui.add_space(16.0);

        // The people, side by side, and how long they were together.
        let everyone = s.everyone();
        let host_id = if we_hosted { s.me.clone() } else if s.host_id.is_empty() { crate::along::HOST.to_owned() } else { s.host_id.clone() };
        let (row, _) = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover());
        let side = 42.0;
        let step = 32.0;
        let room = ((w * 0.55 - side) / step).floor().max(1.0) as usize + 1;
        let more = everyone.len() + s.unnamed;
        let shown = if more > room { room - 1 } else { more.min(everyone.len()) };
        let mut x = row.left();
        let y = row.center().y + 3.0;
        let mut crowned = None;
        for who in everyone.iter().take(shown) {
            let at = Rect::from_min_size(pos2(x, y - side / 2.0), vec2(side, side));
            ui.painter().circle_filled(at.center(), side / 2.0 + 2.5, p.bg.to_opaque());
            mark(ui, at, s, who);
            let hint = if who.id == host_id { format!("{} \u{b7} host", who.name) } else { who.name.clone() };
            ui.interact(at, ui.scope_id().with(("face", &who.id)), Sense::hover()).on_hover_text(hint);
            if who.id == host_id {
                crowned = Some(at);
            }
            x += step;
        }
        if more > shown {
            let at = Rect::from_min_size(pos2(x, y - side / 2.0), vec2(side, side));
            ui.painter().circle_filled(at.center(), side / 2.0 + 2.5, p.bg.to_opaque());
            let (fill, ink) = more_chip(&p);
            ui.painter().circle_filled(at.center(), side / 2.0, fill);
            ui.painter().text(at.center(), Align2::CENTER_CENTER, format!("+{}", more - shown), FontId::new(14.0, theme::bold()), ink);
            x += step;
        }
        if let Some(at) = crowned {
            crown(ui, pos2(at.center().x, at.top() + 3.0), 15.0);
        }
        let words = Rect::from_min_max(pos2(x + side - step + 14.0, row.top() + 3.0), row.max);
        font_in(ui, words.with_max_y(words.center().y + 1.0), &if s.others().is_empty() { format!("{} of music", crate::stats::length(s.length())) } else { format!("{} together", crate::stats::length(s.length())) }, FontId::new(17.0, theme::bold()), p.text);
        let with = match party_log::with_names(&s.others()) {
            Some(names) => format!("You, {names}"),
            None => "Just you".to_owned(),
        };
        text_in(ui, words.with_min_y(words.center().y + 2.0), &with, 12.5, p.dim);
        closed
    }

    /// The party in figures, as tiles (the stats card's): only those with something in
    /// them.
    fn figures(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        // (Skips aside, as everywhere on the card: see `Stretch::counted`.)
        let n = s.counted_len();
        let people = s.people_count();
        let mut figures = Vec::new();
        if n > 0 {
            figures.push(("\u{f001}", if n == 1 { "Song" } else { "Songs" }, n.to_string()));
        }
        figures.push(("\u{f0c0}", if people == 1 { "Person" } else { "People" }, people.to_string()));
        // (A recap kept before reactions were has no count of them: not a zero.)
        let reactions = s.reactions_total();
        if s.reacts_kept && reactions > 0 {
            figures.push(("\u{f118}", if reactions == 1 { "Reaction" } else { "Reactions" }, reactions.to_string()));
        }
        let chapters = self.night.chapters.len();
        if chapters > 0 {
            figures.push(("\u{f03a}", if chapters == 1 { "Chapter" } else { "Chapters" }, chapters.to_string()));
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let gap = 10.0;
        let big = FontId::new(19.0, theme::bold());
        let tw = (row.width() - gap * (figures.len() - 1) as f32) / figures.len() as f32;
        for (i, (icon, label, value)) in figures.iter().enumerate() {
            let t = Rect::from_min_size(pos2(row.left() + i as f32 * (tw + gap), row.top()), vec2(tw, row.height()));
            tile(ui, t, false);
            let inner = t.shrink2(vec2(12.0, 10.0));
            icon_at(ui, pos2(inner.left() + 5.0, inner.top() + 6.0), icon, 10.5, p.accent);
            text_in(ui, Rect::from_min_max(pos2(inner.left() + 16.0, inner.top() - 1.0), pos2(inner.right(), inner.top() + 13.0)), label, 11.5, p.dim);
            font_in(ui, Rect::from_min_max(pos2(inner.left(), inner.top() + 17.0), inner.max), value, big.clone(), p.text);
        }
    }

    /// The night in its chapters (where its sound changed), each a card, over a bar of
    /// its time coloured by chapter, its peak moment marked.
    fn the_night(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let chapters = &self.night.chapters;
        let Some((first, last)) = chapters.first().zip(chapters.last()) else { return };
        section(ui, "The night");
        let w = ui.available_width();
        let (t0, t1) = (first.start, last.end.max(first.start + 1));
        let span = (t1 - t0) as f32;
        let k = chapters.len();
        let gap = 10.0;
        // (One chapter, or no room: each a row of its own, its reactions beside its covers.)
        let side = k > 1 && w >= 440.0;
        let tall = 158.0;
        // Side by side, each as wide as its share of the night (so its edges sit over
        // the bar's), but none narrower than its words need.
        let widths: Vec<f32> = if side {
            let room = w - gap * (k - 1) as f32;
            // (Its times, the widest of its lines, whole: "10:05 PM – 11:43 PM" is long.)
            let times = chapters.iter().map(|c| width_of(ui, &format!("{} \u{2013} {}", clock(c.start), clock(c.end)), &FontId::monospace(11.5))).fold(0.0f32, f32::max);
            let least = (room / k as f32).min((times + 14.0 + 24.0).max(128.0));
            let mut widths: Vec<f32> = chapters.iter().map(|c| room * (c.end - c.start) as f32 / span).collect();
            for _ in 0..k {
                let short: f32 = widths.iter().filter(|w| **w < least).map(|w| least - w).sum();
                if short <= 0.5 {
                    break;
                }
                let spare: f32 = widths.iter().filter(|w| **w > least).map(|w| w - least).sum();
                let keep = ((spare - short) / spare.max(1.0)).max(0.0);
                widths = widths.iter().map(|w| if *w <= least { least } else { least + (w - least) * keep }).collect();
            }
            widths
        } else {
            vec![w; k]
        };
        let (area, _) = ui.allocate_exact_size(vec2(w, if side { tall } else { k as f32 * (tall - 34.0 + gap) - gap }), Sense::hover());
        let mut x = area.left();
        for (i, c) in chapters.iter().enumerate() {
            let card = if side { Rect::from_min_size(pos2(x, area.top()), vec2(widths[i], tall)) } else { Rect::from_min_size(pos2(area.left(), area.top() + i as f32 * (tall - 34.0 + gap)), vec2(w, tall - 34.0)) };
            x += widths[i] + gap;
            tile(ui, card, false);
            let inner = card.shrink2(vec2(12.0, 11.0));
            ui.painter().circle_filled(pos2(inner.left() + 4.0, inner.top() + 8.0), 4.0, chapter_colour(i));
            font_in(ui, Rect::from_min_max(pos2(inner.left() + 14.0, inner.top()), pos2(inner.right(), inner.top() + 16.0)), &format!("{} \u{2013} {}", clock(c.start), clock(c.end)), FontId::monospace(11.5), p.dim);
            let name = match &c.style {
                Some(style) => style.clone(),
                None => "One sound all night".to_owned(),
            };
            font_in(ui, Rect::from_min_max(pos2(inner.left(), inner.top() + 20.0), pos2(inner.right(), inner.top() + 40.0)), &name, FontId::new(15.0, theme::bold()), p.text);
            // (Its songs as the card counts them: skips left out, see `Stretch::counted`.)
            let songs = plural((c.from..c.to).filter(|&i| s.counted(i)).count() as u64, "song", "songs");
            let sub_at = Rect::from_min_max(pos2(inner.left(), inner.top() + 42.0), pos2(inner.right(), inner.top() + 58.0));
            if c.peak {
                // "4 songs · the peak", where both fit; else the songs alone, never with
                // a "·" left hanging after them.
                let peak = "the peak";
                let pw = width_of(ui, peak, &FontId::new(11.5, theme::bold()));
                let sw = width_of(ui, &format!("{songs} \u{b7} "), &FontId::proportional(12.0));
                if sw + pw <= sub_at.width() {
                    text_in(ui, sub_at.with_max_x(sub_at.left() + sw + 0.5), &format!("{songs} \u{b7} "), 12.0, p.dim);
                    font_in(ui, Rect::from_min_max(pos2(sub_at.left() + sw, sub_at.top()), sub_at.max), peak, FontId::new(11.5, theme::bold()), p.accent);
                } else {
                    text_in(ui, sub_at, &songs, 12.0, p.dim);
                }
            } else {
                text_in(ui, sub_at, &songs, 12.0, p.dim);
            }
            // Its covers: the songs it reacted to most, else the first it played.
            let mut picks: Vec<usize> = (c.from..c.to).filter(|&i| s.counted(i)).collect();
            picks.sort_by_key(|&i| std::cmp::Reverse(s.reactions.iter().filter(|r| r.play == i).map(|r| r.n as u64).sum::<u64>()));
            let mut keys: Vec<&str> = Vec::new();
            let shown: Vec<usize> = picks.into_iter().filter(|&i| !keys.contains(&s.plays[i].key.as_str()) && { keys.push(&s.plays[i].key); true }).take(3).collect();
            let side_c = 38.0;
            let fit = (((inner.width() + 6.0) / (side_c + 6.0)).floor() as usize).max(1);
            for (j, &i) in shown.iter().take(fit).enumerate() {
                let at = Rect::from_min_size(pos2(inner.left() + j as f32 * (side_c + 6.0), inner.top() + 64.0), vec2(side_c, side_c));
                cover(ui, at, art_of(&s.plays[i]).as_deref(), 6.0, &s.plays[i].track.name, Kind::Album);
            }
            if c.reactions > 0 && side {
                let line = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 18.0), inner.max);
                let mut lx = line.left();
                if let Some(e) = &c.emoji {
                    crate::reactions::draw(ui, Rect::from_min_size(pos2(lx, line.center().y - 8.0), vec2(16.0, 16.0)), e);
                    lx += 21.0;
                }
                let count = c.reactions.to_string();
                let bold = FontId::new(13.0, theme::bold());
                font_in(ui, Rect::from_min_max(pos2(lx, line.top()), line.max), &count, bold.clone(), p.accent);
                lx += width_of(ui, &count, &bold) + 5.0;
                text_in(ui, Rect::from_min_max(pos2(lx, line.top()), line.max), if c.reactions == 1 { "reaction" } else { "reactions" }, 12.0, p.dim);
            } else if c.reactions > 0 {
                // (Stacked: beside its covers.)
                let line = Rect::from_min_max(pos2(inner.left() + 3.0 * (side_c + 6.0) + 8.0, inner.top() + 64.0), pos2(inner.right(), inner.top() + 64.0 + side_c));
                if let Some(e) = &c.emoji {
                    crate::reactions::draw(ui, Rect::from_min_size(pos2(line.left(), line.center().y - 8.0), vec2(16.0, 16.0)), e);
                }
                text_in(ui, Rect::from_min_max(pos2(line.left() + 21.0, line.top()), line.max), &plural(c.reactions, "reaction", "reactions"), 12.0, p.dim);
            }
        }

        // The bar: the night's time, a colour for each chapter, and its peak moment.
        let at_x = |bar: Rect, t: u64| bar.left() + bar.width() * (t.clamp(t0, t1) - t0) as f32 / span;
        let peak = self.night.peak.filter(|(at, _)| (t0..=t1).contains(at));
        ui.add_space(if peak.is_some() { 6.0 } else { 12.0 });
        if let Some((at, n)) = peak {
            let (row, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
            let px = at_x(row, at);
            crate::reactions::draw(ui, Rect::from_center_size(pos2(px, row.center().y - 1.0), vec2(18.0, 18.0)), "fire");
            ui.painter().vline(px, row.bottom() - 3.0..=row.bottom() + 2.0, Stroke::new(1.5, p.text.gamma_multiply(0.6)));
            let words = format!("{} \u{b7} {n} in 2 min", clock(at));
            let font = FontId::monospace(11.0);
            let ww = width_of(ui, &words, &font);
            let right = px + 14.0 + ww <= row.right();
            let lx = if right { px + 14.0 } else { px - 14.0 };
            // And the song that was playing then, where there is room for it.
            // (A skip isn't one of the night's songs: then the next that is, in the two
            // minutes, or none.)
            let then = s.plays.iter().rposition(|pl| pl.at <= at).unwrap_or(0);
            let heard = (then..s.plays.len()).take_while(|&i| i == then || s.plays[i].at < at + 120_000).find(|&i| s.counted(i));
            let song = heard.map(|i| s.plays[i].track.name.clone()).filter(|n| !n.trim().is_empty());
            let room = if right { row.right() - lx } else { lx - row.left() } - ww;
            let named = song.map(|song| crate::views::fit_title(&format!(" \u{b7} {song}"), room, |t| width_of(ui, t, &FontId::proportional(11.5)))).filter(|t| room >= 60.0 && t.chars().count() > 4);
            // (Left of the mark, the two end at it; right of it, they start there.)
            let named_w = named.as_ref().map_or(0.0, |t| width_of(ui, t, &FontId::proportional(11.5)));
            let words_end = if right { lx + ww } else { lx - named_w };
            ui.painter().text(pos2(words_end, row.center().y), Align2::RIGHT_CENTER, words, font, p.text);
            if let Some(named) = named {
                ui.painter().text(pos2(words_end, row.center().y), Align2::LEFT_CENTER, named, FontId::proportional(11.5), p.dim);
            }
        }
        let (bar, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
        for (i, c) in chapters.iter().enumerate() {
            let (l, r) = (at_x(bar, c.start), at_x(bar, c.end));
            let seg = Rect::from_min_max(pos2(l + if i > 0 { 1.5 } else { 0.0 }, bar.top()), pos2(r - if i + 1 < k { 1.5 } else { 0.0 }, bar.bottom()));
            let round = egui::CornerRadius { nw: if i == 0 { 4 } else { 0 }, sw: if i == 0 { 4 } else { 0 }, ne: if i + 1 == k { 4 } else { 0 }, se: if i + 1 == k { 4 } else { 0 } };
            ui.painter().rect_filled(seg, round, chapter_colour(i));
        }
        // Its times: where it began, where each chapter did, where it ended; each under
        // its divider, those that would run into another left out.
        let (ticks, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
        let font = FontId::monospace(10.5);
        let end_text = clock(t1);
        let end_w = width_of(ui, &end_text, &font);
        ui.painter().text(pos2(ticks.left(), ticks.center().y + 1.0), Align2::LEFT_CENTER, clock(t0), font.clone(), p.dim);
        let mut free = ticks.left() + width_of(ui, &clock(t0), &font) + 10.0;
        for c in chapters.iter().skip(1) {
            let tx = at_x(ticks, c.start);
            let text = clock(c.start);
            let tw = width_of(ui, &text, &font);
            if tx - tw / 2.0 >= free && tx + tw / 2.0 + 10.0 <= ticks.right() - end_w {
                ui.painter().text(pos2(tx, ticks.center().y + 1.0), Align2::CENTER_CENTER, text, font.clone(), p.dim);
                free = tx + tw / 2.0 + 10.0;
            }
        }
        ui.painter().text(pos2(ticks.right(), ticks.center().y + 1.0), Align2::RIGHT_CENTER, end_text, font, p.dim);
    }

    /// Everyone in it, the longest there first: their time in it, picks and reactions,
    /// the reaction they sent most and their pick that got the most. Columns with
    /// nothing in them are left out.
    fn who_was_there(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let rows = &self.night.rows;
        if rows.is_empty() {
            return;
        }
        let base = section(ui, "Who was there");
        let w = ui.available_width();
        let row_h = 36.0;
        // Its rows alone, 8 points over the first and under the last: the columns are
        // headed over it, on the section's own line (a strip for them in the panel
        // left it empty at its left, over the first name).
        let (panel, _) = ui.allocate_exact_size(vec2(w, 8.0 + rows.len() as f32 * row_h + 8.0), Sense::hover());
        tile(ui, panel, false);
        let inner = panel.shrink2(vec2(14.0, 0.0));
        // The columns, from the left: who, then each figure right-aligned to its own edge
        // (see `who_columns`: on a narrow card the secondary ones go, never the names).
        let cols = who_columns(w, inner.width(), rows.iter().any(|r| r.time_in.is_some()), s.reacts_kept && rows.iter().any(|r| r.reacts > 0), rows.iter().any(|r| r.pleaser.is_some()));
        let WhoColumns { name_w, time_w, picks_w, reacts_w, go_w, .. } = cols;
        let (timed, reacted, pleased) = (time_w > 0.0, reacts_w > 0.0, cols.pleaser_w > 0.0);
        let time_r = inner.left() + name_w + time_w;
        let picks_r = time_r + picks_w;
        let reacts_r = picks_r + reacts_w;
        let go_c = reacts_r + go_w / 2.0;
        let pleaser_l = reacts_r + go_w + PLEASER_GAP;
        // Each heading on its column's own edge, its letters standing where the
        // section's heading's do.
        let head = FontId::proportional(11.5);
        let head_top = crate::views::text_top(ui, &head, base - caps(ui, &head) / 2.0);
        let say = |x: f32, align: egui::Align, text: &str| {
            let galley = ui.painter().layout_no_wrap(text.to_owned(), head.clone(), p.dim);
            let left = match align {
                egui::Align::Min => x,
                egui::Align::Center => x - galley.size().x / 2.0,
                egui::Align::Max => x - galley.size().x,
            };
            ui.painter().galley(pos2(left, head_top), galley, p.dim);
        };
        if timed {
            say(time_r, egui::Align::Max, "Time in");
        }
        say(picks_r, egui::Align::Max, "Picks");
        if reacted {
            say(reacts_r, egui::Align::Max, "Reacts");
            say(go_c, egui::Align::Center, "Go-to");
        }
        if pleased {
            say(pleaser_l, egui::Align::Min, "Crowd pleaser");
        }
        let figure = FontId::monospace(12.5);
        for (i, row) in rows.iter().enumerate() {
            let y = panel.top() + 8.0 + i as f32 * row_h + row_h / 2.0;
            let at = Rect::from_center_size(pos2(inner.left() + 12.0, y), vec2(24.0, 24.0));
            mark(ui, at, s, &row.who);
            text_in(ui, Rect::from_min_max(pos2(at.right() + 9.0, y - 9.0), pos2(inner.left() + name_w - 10.0, y + 9.0)), &row.who.name, 13.5, p.text);
            if timed {
                let time = row.time_in.map_or_else(|| "\u{2013}".to_owned(), crate::stats::length);
                ui.painter().text(pos2(time_r, y), Align2::RIGHT_CENTER, time, figure.clone(), p.text);
            }
            ui.painter().text(pos2(picks_r, y), Align2::RIGHT_CENTER, row.picks.to_string(), figure.clone(), p.text);
            if reacted {
                ui.painter().text(pos2(reacts_r, y), Align2::RIGHT_CENTER, row.reacts.to_string(), figure.clone(), p.text);
                if let Some(e) = &row.go_to {
                    crate::reactions::draw(ui, Rect::from_center_size(pos2(go_c, y), vec2(18.0, 18.0)), e);
                }
            }
            if pleased && let Some((play, emoji, n)) = &row.pleaser {
                let play = &s.plays[*play];
                let art = Rect::from_min_size(pos2(pleaser_l, y - 11.0), vec2(22.0, 22.0));
                cover(ui, art, art_of(play).as_deref(), 4.0, &play.track.name, Kind::Album);
                let count = n.to_string();
                let count_w = width_of(ui, &count, &figure);
                let right = inner.right();
                ui.painter().text(pos2(right, y), Align2::RIGHT_CENTER, &count, figure.clone(), p.text);
                crate::reactions::draw(ui, Rect::from_center_size(pos2(right - count_w - 11.0, y), vec2(15.0, 15.0)), emoji);
                song_by(ui, Rect::from_min_max(pos2(art.right() + 8.0, y - 9.0), pos2(right - count_w - 24.0, y + 9.0)), &play.track.name, &play.track.artists, FontId::proportional(12.5), p.text, 11.5, p.dim);
            }
        }
    }

    /// The artists played most, and the styles: a plain list with bars, those told only
    /// from the artist marked; how many songs had none; the broad genres.
    fn sound(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let sound = &self.night.sound;
        if sound.artists.is_empty() && sound.styles.is_empty() {
            return;
        }
        section(ui, "Sound of the night");
        let w = ui.available_width();
        let both = !sound.artists.is_empty() && !sound.styles.is_empty();
        let side = both && w >= 500.0;
        let gap = 12.0;
        let col = if side { (w - gap) / 2.0 } else { w };
        let weak = sound.styles.iter().any(|(_, _, weak)| *weak);
        let notes: Vec<String> = [
            weak.then(|| "\u{2248} guessed from the artist".to_owned()),
            (sound.unknown > 0).then(|| format!("No style found for {}", plural(sound.unknown as u64, "song", "songs"))),
            (!sound.genres.is_empty()).then(|| sound.genres.iter().map(|(g, share)| format!("{g} {}%", (share * 100.0).round())).collect::<Vec<_>>().join(" \u{b7} ")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let artists_h = if sound.artists.is_empty() { 0.0 } else { 40.0 + sound.artists.len() as f32 * 30.0 + 6.0 };
        let styles_h = if sound.styles.is_empty() { 0.0 } else { 40.0 + sound.styles.len() as f32 * 26.0 + 6.0 + notes.len() as f32 * 18.0 + 4.0 };
        let tall = if side { artists_h.max(styles_h) } else { artists_h + styles_h + if both { gap } else { 0.0 } };
        let (area, _) = ui.allocate_exact_size(vec2(w, tall), Sense::hover());
        let (a_rect, s_rect) = if side {
            (Rect::from_min_size(area.min, vec2(col, tall)), Rect::from_min_size(pos2(area.left() + col + gap, area.top()), vec2(col, tall)))
        } else {
            (Rect::from_min_size(area.min, vec2(w, artists_h)), Rect::from_min_size(pos2(area.left(), area.top() + artists_h + if both { gap } else { 0.0 }), vec2(w, styles_h)))
        };
        if !sound.artists.is_empty() {
            tile(ui, a_rect, false);
            let inner = a_rect.shrink2(vec2(14.0, 12.0));
            text_in(ui, Rect::from_min_size(inner.min, vec2(inner.width(), 18.0)), "Top artists", 12.0, p.dim);
            for (i, (artist, n)) in sound.artists.iter().enumerate() {
                let y = inner.top() + 28.0 + i as f32 * 30.0 + 15.0;
                ui.painter().text(pos2(inner.left() + 4.0, y), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(11.5), p.dim);
                let lead = |pl: &&party_log::Play| crate::stats::first_artist(&pl.track).eq_ignore_ascii_case(artist);
                let art = crate::stats::known_face(artist).or_else(|| demo_portrait(s, artist)).or_else(|| s.plays.iter().filter(lead).find_map(art_of));
                let at = Rect::from_center_size(pos2(inner.left() + 30.0, y), vec2(24.0, 24.0));
                cover(ui, at, art.as_deref(), 12.0, artist, Kind::Artist);
                let count = n.to_string();
                ui.painter().text(pos2(inner.right(), y), Align2::RIGHT_CENTER, &count, FontId::monospace(12.5), p.accent);
                text_in(ui, Rect::from_min_max(pos2(at.right() + 10.0, y - 9.0), pos2(inner.right() - 26.0, y + 9.0)), artist, 13.5, p.text);
            }
        }
        if !sound.styles.is_empty() {
            tile(ui, s_rect, false);
            let inner = s_rect.shrink2(vec2(14.0, 12.0));
            text_in(ui, Rect::from_min_size(inner.min, vec2(inner.width(), 18.0)), "Styles", 12.0, p.dim);
            let font = FontId::proportional(13.0);
            let names: Vec<String> = sound.styles.iter().map(|(n, _, weak)| if *weak { format!("\u{2248} {n}") } else { n.clone() }).collect();
            let name_w = names.iter().map(|n| width_of(ui, n, &font)).fold(0.0f32, f32::max).min(inner.width() * 0.6) + 12.0;
            let top = sound.styles.first().map_or(1.0, |s| s.1.max(0.01));
            for (i, ((_, share, weak), name)) in sound.styles.iter().zip(&names).enumerate() {
                let y = inner.top() + 28.0 + i as f32 * 26.0 + 13.0;
                text_in(ui, Rect::from_min_max(pos2(inner.left(), y - 9.0), pos2(inner.left() + name_w - 8.0, y + 9.0)), name, 13.0, if *weak { p.dim } else { p.text });
                let pct = format!("{}%", (share * 100.0).round());
                let track = Rect::from_min_max(pos2(inner.left() + name_w, y - 3.0), pos2(inner.right() - 40.0, y + 3.0));
                ui.painter().rect_filled(track, 3.0, p.hover);
                let fill = Rect::from_min_size(track.min, vec2((track.width() * share / top).max(6.0), track.height()));
                ui.painter().rect_filled(fill, 3.0, if *weak { p.accent.gamma_multiply(0.5) } else { p.accent });
                ui.painter().text(pos2(inner.right(), y), Align2::RIGHT_CENTER, pct, FontId::monospace(11.5), p.dim);
            }
            let mut y = inner.top() + 28.0 + sound.styles.len() as f32 * 26.0 + 8.0;
            for note in &notes {
                // (The broad genres' line keeps those that fit, whole.)
                let mut note = note.as_str();
                while width_of(ui, note, &FontId::proportional(11.5)) > inner.width()
                    && let Some(cut) = note.rfind(" \u{b7} ")
                {
                    note = &note[..cut];
                }
                text_in(ui, Rect::from_min_max(pos2(inner.left(), y), pos2(inner.right(), y + 16.0)), note, 11.5, p.dim);
                y += 18.0;
            }
        }
    }

    /// The song most reacted to, the one played again, and those saved: each only when there
    /// is one. A click plays it.
    fn favourites(&self, ui: &mut Ui) -> Option<Did> {
        let p = pal();
        let s = &self.r.stretch;
        let f = &self.night.favourites;
        enum Sub {
            Text(Option<String>, String),
            Faces(Vec<Person>),
        }
        let mut tiles: Vec<(String, usize, Sub)> = Vec::new();
        if let Some((play, n, emoji, from)) = &f.loved {
            let by = if *from > 1 { format!(" from {from} people") } else { String::new() };
            tiles.push(("Most reacted".to_owned(), *play, Sub::Text(emoji.clone(), format!("{}{by}", plural(*n, "reaction", "reactions")))));
        }
        if let Some((play, times, by)) = &f.again {
            let times = match times {
                2 => "Played twice".to_owned(),
                3 => "Played three times".to_owned(),
                n => format!("Played {n} times"),
            };
            let names: Vec<Person> = by.iter().map(|w| Person { id: w.id.clone(), name: called(w) }).collect();
            let sub = if names.is_empty() { times } else { format!("{times} \u{b7} picked by {}", and_names(&names)) };
            tiles.push(("Played again".to_owned(), *play, Sub::Text(None, sub)));
        }
        if let Some((play, who)) = f.saved.first() {
            let what = match who.as_slice() {
                [one] => format!("Saved by {}", called(one)),
                _ => format!("Saved by {} of you", who.len()),
            };
            tiles.push((what, *play, Sub::Faces(who.clone())));
        }
        if tiles.is_empty() {
            return None;
        }
        section(ui, "Favourites");
        let w = ui.available_width();
        let gap = 10.0;
        let n = tiles.len();
        // Side by side while each has room for its words; else one under another.
        let side = (w - gap * (n - 1) as f32) / n as f32 >= 250.0;
        let tall = 84.0;
        let tw = if side { (w - gap * (n - 1) as f32) / n as f32 } else { w };
        let (area, _) = ui.allocate_exact_size(vec2(w, if side { tall } else { n as f32 * (tall + gap) - gap }), Sense::hover());
        let mut did = None;
        for (i, (what, play_at, sub)) in tiles.iter().enumerate() {
            let rect = if side { Rect::from_min_size(pos2(area.left() + i as f32 * (tw + gap), area.top()), vec2(tw, tall)) } else { Rect::from_min_size(pos2(area.left(), area.top() + i as f32 * (tall + gap)), vec2(w, tall)) };
            let play = &s.plays[*play_at];
            let playable = play.mix.is_some() && !self.capture;
            let resp = ui.interact(rect, ui.scope_id().with(("favourite", i)), if playable { Sense::click() } else { Sense::hover() });
            let resp = if playable { resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play it") } else { resp };
            tile(ui, rect, resp.hovered() && playable);
            let inner = rect.shrink(12.0);
            let side_c = inner.height();
            let art = Rect::from_min_size(inner.min, vec2(side_c, side_c));
            cover(ui, art, art_of(play).as_deref(), 8.0, &play.track.name, Kind::Album);
            let words = Rect::from_min_max(pos2(art.right() + 11.0, inner.top()), inner.max);
            text_in(ui, Rect::from_min_size(words.min, vec2(words.width(), 16.0)), what, 11.5, p.dim);
            song_by(ui, Rect::from_min_max(pos2(words.left(), words.top() + 18.0), pos2(words.right(), words.top() + 38.0)), &play.track.name, &play.track.artists, FontId::new(14.5, theme::bold()), p.text, 12.5, p.dim);
            let line = Rect::from_min_max(pos2(words.left(), words.top() + 42.0), pos2(words.right(), words.top() + 60.0));
            match sub {
                Sub::Text(emoji, text) => {
                    let mut lx = line.left();
                    if let Some(e) = emoji {
                        crate::reactions::draw(ui, Rect::from_min_size(pos2(lx, line.center().y - 8.0), vec2(16.0, 16.0)), e);
                        lx += 20.0;
                    }
                    text_in(ui, Rect::from_min_max(pos2(lx, line.top()), line.max), text, 12.0, p.dim);
                }
                Sub::Faces(who) => {
                    let side_f = 20.0;
                    for (k, person) in who.iter().take(6).enumerate() {
                        let at = Rect::from_min_size(pos2(line.left() + k as f32 * 14.0, line.center().y - side_f / 2.0), vec2(side_f, side_f));
                        ui.painter().circle_filled(at.center(), side_f / 2.0 + 1.5, p.bg.to_opaque());
                        mark(ui, at, s, person);
                    }
                    let names: Vec<Person> = who.iter().map(|w| Person { id: w.id.clone(), name: called(w) }).collect();
                    ui.interact(line, ui.scope_id().with(("saved-by", i)), Sense::hover()).on_hover_text(format!("Saved by {}", and_names(&names)));
                }
            }
            if resp.clicked() && playable {
                did = Some(Did::Play(*play_at));
            }
        }
        // The other songs saved, each with how many saved it.
        let also: Vec<&(usize, Vec<Person>)> = f.saved.iter().skip(1).take(if w >= 440.0 { 3 } else { 2 }).collect();
        if !also.is_empty() {
            ui.add_space(gap);
            let (row, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
            ui.painter().rect_filled(row, 12.0, p.hover.gamma_multiply(0.35));
            let inner = row.shrink2(vec2(14.0, 0.0));
            let label = "Also saved";
            text_in(ui, Rect::from_min_max(inner.min, pos2(inner.left() + 80.0, inner.bottom())), label, 12.0, p.dim);
            let left = inner.left() + width_of(ui, label, &FontId::proportional(12.0)) + 18.0;
            let iw = (inner.right() - left) / also.len() as f32;
            for (k, (play, who)) in also.iter().enumerate() {
                let play = &s.plays[*play];
                let x = left + k as f32 * iw;
                let art = Rect::from_min_size(pos2(x, row.center().y - 12.0), vec2(24.0, 24.0));
                cover(ui, art, art_of(play).as_deref(), 4.0, &play.track.name, Kind::Album);
                let by = format!("by {}", who.len());
                let by_w = width_of(ui, &by, &FontId::proportional(11.5));
                let words = Rect::from_min_max(pos2(art.right() + 8.0, row.top()), pos2(x + iw - 12.0, row.bottom()));
                let song = Rect::from_min_max(words.min, pos2((words.right() - by_w - 6.0).max(words.left()), words.bottom()));
                song_by(ui, song, &play.track.name, &play.track.artists, FontId::new(12.5, theme::bold()), p.text, 11.5, p.dim);
                text_in(ui, Rect::from_min_max(pos2(song.right() + 6.0, words.top()), words.max), &by, 11.5, p.dim);
            }
        }
        did
    }

    /// The songs it opened and closed with, each on one line, with when.
    fn ends(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        // (Of the songs counted: a skip neither opens nor closes it.)
        let mut counted = (0..s.plays.len()).filter(|&i| s.counted(i)).map(|i| &s.plays[i]);
        let Some(first) = counted.next() else { return };
        let last = counted.last();
        ui.add_space(12.0);
        let w = ui.available_width();
        let (row, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
        ui.painter().rect_filled(row, 12.0, p.hover.gamma_multiply(0.35));
        let halves: Vec<(&str, &party_log::Play)> = match last {
            None => vec![("The only song", first)],
            Some(last) => vec![("Opened with", first), ("Closed with", last)],
        };
        let hw = row.width() / halves.len() as f32;
        for (i, (what, play)) in halves.iter().enumerate() {
            let half = Rect::from_min_size(row.min + vec2(i as f32 * hw, 0.0), vec2(hw, row.height())).shrink2(vec2(12.0, 9.0));
            if i > 0 {
                ui.painter().vline(half.left() - 12.0, half.y_range(), Stroke::new(1.0, p.border));
            }
            let art = Rect::from_min_size(half.min, vec2(half.height(), half.height()));
            cover(ui, art, art_of(play).as_deref(), 5.0, &play.track.name, Kind::Album);
            let words = Rect::from_min_max(pos2(art.right() + 10.0, half.top()), half.max);
            text_in(ui, words.with_max_y(words.center().y - 1.0), &format!("{what} \u{b7} {}", clock(play.at)), 11.0, p.dim);
            song_by(ui, words.with_min_y(words.center().y + 1.0), &play.track.name, &play.track.artists, FontId::new(13.0, theme::bold()), p.text, 11.5, p.dim);
        }
    }
}

/// A made-up recap's top artist's picture, from the showcase a test run has (see
/// `show_set`).
fn demo_portrait(s: &Stretch, artist: &str) -> Option<String> {
    if s.room != "noobify-demo" {
        return None;
    }
    let pic = crate::show_set()?.artists.iter().find(|a| a.name.eq_ignore_ascii_case(artist))?;
    crate::show_pic(&pic.cover)
}

/// A small heading over a part of the recap.
fn label(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    font_in(ui, Rect::from_min_max(pos2(rect.left(), rect.top() + 4.0), pos2(rect.right(), rect.bottom() - 4.0)), text, FontId::new(12.5, theme::bold()), pal().dim);
}

/// Under the card: every song in the order it played, and the party's mix.
fn after_card(ui: &mut Ui, r: &Recap, width: f32, saved: bool) -> Option<Did> {
    let s = &r.stretch;
    let mut did = None;
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.vertical(|ui| {
            let w = width - 2.0 * PAD;
            ui.set_width(w);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            if let Some(d) = mix_card(ui, r, saved) {
                did = Some(d);
            }
            if s.plays.is_empty() {
                return;
            }
            ui.add_space(14.0);
            label(ui, &format!("Tracklist \u{b7} {}", plural(s.plays.len() as u64, "song", "songs")));
            let last = s.plays.len() - 1;
            for (i, play) in s.plays.iter().enumerate() {
                if let Some(d) = track_row(ui, s, i, play, i != last && play.heard < party_log::SKIPPED) {
                    did = Some(d);
                }
            }
            ui.add_space(18.0);
        });
    });
    did
}

/// One song of the tracklist: its place, cover, name and artist, who picked it, and
/// the reactions it got. Clicked, the party's songs play from it.
fn track_row(ui: &mut Ui, s: &Stretch, i: usize, play: &party_log::Play, skipped: bool) -> Option<Did> {
    let p = pal();
    let w = ui.available_width();
    let playable = play.mix.is_some();
    let (row, resp) = ui.allocate_exact_size(vec2(w, 48.0), if playable { Sense::click() } else { Sense::hover() });
    if !ui.is_rect_visible(row) {
        return None;
    }
    let resp = if playable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp.on_hover_text("A song from someone's own files, with no copy of it here: it can't play")
    };
    if resp.hovered() && playable {
        ui.painter().rect_filled(row.expand2(vec2(8.0, 0.0)), 8.0, p.text.gamma_multiply(0.05));
    }
    let ink = if playable { p.text } else { p.dim };
    let num = Rect::from_min_size(row.min, vec2(26.0, row.height()));
    if resp.hovered() && playable {
        icon_at(ui, num.center(), "\u{f04b}", 11.0, p.text);
    } else {
        ui.painter().text(num.center(), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(12.0), p.dim);
    }
    let art = Rect::from_min_size(pos2(num.right() + 6.0, row.center().y - 19.0), vec2(38.0, 38.0));
    cover(ui, art, art_of(play).as_deref(), 6.0, &play.track.name, Kind::Album);
    // Who picked it, and its reactions, on the right.
    let wide = w >= 440.0;
    let react_w = if s.reacts_kept { 92.0 } else { 0.0 };
    let by_w = if wide { 118.0 } else { 26.0 };
    let right = row.right();
    let reactions = s.reactions_on(i);
    if !reactions.is_empty() {
        let total: u64 = reactions.iter().map(|(_, n)| n).sum();
        let count = Rect::from_min_max(pos2(right - 26.0, row.top()), pos2(right, row.bottom()));
        ui.painter().text(count.right_center(), Align2::RIGHT_CENTER, total.to_string(), FontId::monospace(12.0), p.dim);
        // The most sent first, reading left to right.
        let shown = reactions.len().min(3);
        let mut x = count.left() - 4.0 - 20.0 * shown as f32;
        for (e, _) in reactions.iter().take(shown) {
            crate::reactions::draw(ui, Rect::from_min_size(pos2(x + 2.0, row.center().y - 9.0), vec2(18.0, 18.0)), e);
            x += 20.0;
        }
        let hint: Vec<String> = reactions.iter().map(|(e, n)| format!("{} {n}", crate::reactions::called(e))).collect();
        ui.interact(Rect::from_min_max(pos2(right - react_w, row.top()), row.max), ui.scope_id().with(("reacts", i)), Sense::hover()).on_hover_text(hint.join(" \u{b7} "));
    }
    let who = Person { id: play.by.clone(), name: s.name_of(&play.by) };
    let by = Rect::from_min_max(pos2(right - react_w - by_w, row.top()), pos2(right - react_w - 8.0, row.bottom()));
    let mark_at = Rect::from_center_size(pos2(by.left() + 10.0, row.center().y), vec2(20.0, 20.0));
    mark(ui, mark_at, s, &who);
    if wide {
        text_in(ui, Rect::from_min_max(pos2(mark_at.right() + 7.0, row.top()), by.max), &who.name, 12.0, p.dim);
    }
    ui.interact(mark_at, ui.scope_id().with(("by", i)), Sense::hover()).on_hover_text(format!("Picked by {}", called(&who)));
    let words = Rect::from_min_max(pos2(art.right() + 10.0, row.top()), pos2(by.left() - 10.0, row.bottom()));
    let mid = row.center().y;
    font_in(ui, Rect::from_min_max(pos2(words.left(), mid - 17.0), pos2(words.right(), mid - 1.0)), &play.track.name, FontId::new(13.5, theme::bold()), ink);
    let mut sub = play.track.artists.clone();
    if skipped {
        sub = if sub.is_empty() { "skipped".to_owned() } else { format!("{sub} \u{b7} skipped") };
    }
    text_in(ui, Rect::from_min_max(pos2(words.left(), mid + 1.0), pos2(words.right(), mid + 17.0)), &sub, 12.0, p.dim);
    (resp.clicked() && playable).then_some(Did::Play(i))
}

/// The party's mix: its covers, how many songs, and where a click takes it (its list).
fn mix_card(ui: &mut Ui, r: &Recap, saved: bool) -> Option<Did> {
    let p = pal();
    let (mix, left) = r.stretch.mix();
    let w = ui.available_width();
    ui.add_space(4.0);
    label(ui, "Party mix");
    let open = !mix.is_empty();
    let (tile, resp) = ui.allocate_exact_size(vec2(w, 96.0), if open { Sense::click() } else { Sense::hover() });
    let resp = if open { resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open the mix as a list: play it, download it or save it to your library") } else { resp };
    ui.painter().rect_filled(tile, 14.0, p.hover.gamma_multiply(if resp.hovered() { 0.9 } else { 0.6 }));
    let inner = tile.shrink(12.0);
    // Four covers in a square, as a playlist's.
    let side = inner.height();
    let square = Rect::from_min_size(inner.min, vec2(side, side));
    let arts: Vec<Option<String>> = r.stretch.plays.iter().enumerate().filter(|&(i, p)| p.mix.is_some() && r.stretch.counted(i)).map(|(_, p)| art_of(p)).take(4).collect();
    if arts.len() >= 4 {
        let q = side / 2.0;
        for (k, art) in arts.iter().enumerate() {
            let cell = Rect::from_min_size(square.min + vec2((k % 2) as f32 * q, (k / 2) as f32 * q), vec2(q, q));
            cover(ui, cell, art.as_deref(), 0.0, &format!("{}{k}", r.id()), Kind::Album);
        }
        ui.painter().rect_stroke(square, 8.0, Stroke::new(3.0, p.hover.gamma_multiply(0.6).to_opaque()), egui::StrokeKind::Inside);
    } else {
        cover(ui, square, arts.first().cloned().flatten().as_deref(), 8.0, &r.mix_name(), Kind::Playlist);
    }
    let words = Rect::from_min_max(pos2(square.right() + 14.0, inner.top()), pos2(inner.right() - 28.0, inner.bottom()));
    let mid = words.center().y;
    let title = if open { format!("Party mix \u{b7} {}", plural(mix.len() as u64, "song", "songs")) } else { "Party mix".to_owned() };
    font_in(ui, Rect::from_min_max(pos2(words.left(), mid - 22.0), pos2(words.right(), mid - 2.0)), &title, FontId::new(16.0, theme::bold()), p.text);
    let sub = if !open {
        "Nothing played long enough for a mix".to_owned()
    } else if saved {
        "Saved to your library \u{b7} open it as a list".to_owned()
    } else {
        "The songs heard, in the order they played. Open it to play, download or save".to_owned()
    };
    text_in(ui, Rect::from_min_max(pos2(words.left(), mid + 1.0), pos2(words.right(), mid + 19.0)), &sub, 12.0, if saved { p.accent } else { p.dim });
    if open {
        icon_at(ui, pos2(inner.right() - 8.0, mid), "\u{f054}", 13.0, if resp.hovered() { p.text } else { p.dim });
    }
    if left > 0 {
        ui.add_space(6.0);
        let words = if left == 1 { "1 song from someone's own files had no copy here, so the mix leaves it out.".to_owned() } else { format!("{left} songs from others' own files had no copy here, so the mix leaves them out.") };
        let (row, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
        text_in(ui, row, &words, 11.5, p.dim);
    }
    (resp.clicked() && open).then_some(Did::OpenMix)
}

impl App {
    /// Under "Start a party" in the party's view: the last few parties, each opening
    /// its recap again.
    pub(crate) fn past_parties_ui(&mut self, ui: &mut Ui) {
        let past = party_log::past();
        if past.is_empty() {
            return;
        }
        let p = pal();
        ui.add_space(18.0);
        ui.label(egui::RichText::new("Past parties").strong().family(theme::bold()).size(14.0));
        ui.add_space(4.0);
        let today = crate::stats::day_of(crate::now_secs());
        for r in &past {
            let s = &r.stretch;
            let saved = r.saved || self.playlists.iter().any(|c| c.name == r.mix_name());
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if saved { "See its recap" } else { "See its recap: its mix isn't saved yet" });
            if resp.hovered() {
                ui.painter().rect_filled(rect, 8.0, p.hover);
            }
            let mark = Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(32.0, 32.0));
            ui.painter().circle_filled(mark.center(), 16.0, p.accent.gamma_multiply(0.2));
            icon_at(ui, mark.center(), "\u{f0c0}", 13.0, p.accent);
            // A mix still to save: a dot on the mark, as something new waits.
            if !saved && !s.mix().0.is_empty() {
                let dot = mark.right_top() + vec2(-3.0, 3.0);
                ui.painter().circle_filled(dot, 4.5, p.bg.to_opaque());
                ui.painter().circle_filled(dot, 3.0, p.accent2);
            }
            let left = mark.right() + 10.0;
            let mid = rect.center().y;
            let whos = r.name.clone().map_or_else(|| past_with(&s.others()), |name| vec![name]);
            let words = Rect::from_min_max(pos2(left, mid - 17.0), pos2(rect.right() - 6.0, mid - 1.0));
            let font = FontId::new(14.0, theme::bold());
            let who = fitting(ui, &whos, &font, words.width());
            font_in(ui, words, who, font, p.text);
            let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), today);
            let n = s.counted_len();
            let long = crate::stats::length(s.length());
            let subs = [format!("{day} \u{b7} {n} song{} \u{b7} {long}", if n == 1 { "" } else { "s" }), format!("{day} \u{b7} {long}"), day];
            let sub = fitting(ui, &subs, &FontId::proportional(12.0), words.width());
            text_in(ui, Rect::from_min_max(pos2(left, mid + 1.0), pos2(rect.right() - 6.0, mid + 17.0)), sub, 12.0, p.dim);
            // (What there was no room for is said when it is pointed at.)
            if (who, sub) != (&whos[0], &subs[0]) {
                resp = resp.on_hover_text(format!("{}\n{}", whos[0], subs[0]));
            }
            if resp.clicked() {
                party_log::show(Some(r.id()));
            }
        }
    }
}

/// Who a party without a name was with, in fewer and fewer words.
fn past_with(names: &[String]) -> Vec<String> {
    let Some(all) = party_log::with_names(names) else { return vec!["A listening party".to_owned()] };
    let mut ways = vec![format!("With {all}"), all];
    if let [first, second, rest @ ..] = names {
        if !rest.is_empty() {
            ways.push(format!("{first}, {second} +{}", rest.len()));
        }
        ways.push(format!("{first} +{}", rest.len() + 1));
    }
    ways
}

/// The first of `ways` to say something that is no wider than `wide`: the last, if none is.
fn fitting<'a>(ui: &Ui, ways: &'a [String], font: &FontId, wide: f32) -> &'a String {
    let fits = |way: &&String| ui.painter().layout_no_wrap((*way).clone(), font.clone(), Color32::WHITE).size().x <= wide;
    ways.iter().find(fits).unwrap_or(&ways[ways.len() - 1])
}

/// The widths of "Who was there"'s columns: the names, then each figure.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WhoColumns {
    name_w: f32,
    time_w: f32,
    picks_w: f32,
    reacts_w: f32,
    go_w: f32,
    pleaser_w: f32,
}

/// Below this card width "Who was there" keeps its names, time and picks only: the
/// reactions, go-to and crowd pleaser columns go.
const WHO_SECONDARY_FROM: f32 = 420.0;
/// The crowd pleaser column only from this card width.
const WHO_PLEASER_FROM: f32 = 480.0;
/// The names column never narrower than this, while anything else can go first: room
/// for a name of a dozen letters or so after its mark (at 90 the picture's names were
/// cut to six or seven: "Alexand…").
const WHO_NAME_MIN: f32 = 136.0;
/// The crowd pleaser column, made narrower for the names, never narrower than this.
const PLEASER_LEAST: f32 = 140.0;
/// The gap before the crowd pleaser column.
const PLEASER_GAP: f32 = 6.0;

/// "Who was there"'s columns for a card `w` wide (its inside `inner_w`): `timed`,
/// `reacted` and `pleased` say which have anything in them. The secondary columns go
/// below `WHO_SECONDARY_FROM`, then one at a time (pleaser, reactions, time) while the
/// names would be narrower than `WHO_NAME_MIN`; no width is ever below 0 and together
/// they never pass `inner_w`.
fn who_columns(w: f32, inner_w: f32, timed: bool, reacted: bool, pleased: bool) -> WhoColumns {
    let inner_w = inner_w.max(0.0);
    let secondary = w >= WHO_SECONDARY_FROM;
    let mut c = WhoColumns {
        name_w: 0.0,
        time_w: if timed { 82.0 } else { 0.0 },
        picks_w: 48.0,
        reacts_w: if reacted && secondary { 56.0 } else { 0.0 },
        go_w: if reacted && secondary { 52.0 } else { 0.0 },
        pleaser_w: if pleased && reacted && secondary && w >= WHO_PLEASER_FROM { (inner_w * 0.36).max(150.0) } else { 0.0 },
    };
    let rest = |c: &WhoColumns| c.time_w + c.picks_w + c.reacts_w + c.go_w + if c.pleaser_w > 0.0 { c.pleaser_w + PLEASER_GAP } else { 0.0 };
    // The crowd pleaser first made narrower for the names, down to its least; then gone.
    if c.pleaser_w > 0.0 && inner_w - rest(&c) < WHO_NAME_MIN {
        let room = inner_w - rest(&WhoColumns { pleaser_w: 0.0, ..c }) - PLEASER_GAP - WHO_NAME_MIN;
        c.pleaser_w = if room >= PLEASER_LEAST { room } else { 0.0 };
    }
    if inner_w - rest(&c) < WHO_NAME_MIN {
        (c.reacts_w, c.go_w) = (0.0, 0.0);
    }
    if inner_w - rest(&c) < WHO_NAME_MIN {
        c.time_w = 0.0;
    }
    if inner_w - rest(&c) < 0.0 {
        c.picks_w = 0.0;
    }
    c.name_w = (inner_w - rest(&c)).max(0.0);
    c
}

/// What the recap's footer says, short enough to fit: its buttons from the right
/// (copy, save, close) and the party link's at the left.
#[derive(Clone, Debug, PartialEq)]
struct FooterWords {
    copy: &'static str,
    save: &'static str,
    share: &'static str,
    close: Option<&'static str>,
    link: Option<&'static str>,
}

/// Where copying the recap's picture is at: not asked, being made, or copied just now.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CopyState {
    Idle,
    Copying,
    Copied,
}

/// The gap between the footer's buttons, and between its two sides.
const FOOTER_GAP: f32 = 8.0;
const FOOTER_SIDES_GAP: f32 = 16.0;

/// The longest footer that fits in `room` (`width` measures a button with its words):
/// whole words first, then a shorter link, then short words, then no Close (the card's
/// own × and Escape still close it). The narrowest is used whatever the room.
fn footer_words(room: f32, has_link: bool, copy: CopyState, width: impl Fn(&str) -> f32) -> FooterWords {
    let copy_words = |short: bool| match copy {
        CopyState::Copying => "Copying\u{2026}",
        CopyState::Copied => "Copied!",
        CopyState::Idle if short => "Copy",
        CopyState::Idle => "Copy PNG",
    };
    let link = |w: &'static str| has_link.then_some(w);
    let ways = [
        FooterWords { copy: copy_words(false), save: "Save PNG", share: "Share link", close: Some("Close"), link: link("Copy party link") },
        FooterWords { copy: copy_words(false), save: "Save PNG", share: "Share link", close: Some("Close"), link: link("Party link") },
        FooterWords { copy: copy_words(true), save: "Save", share: "Share", close: Some("Close"), link: link("Link") },
        FooterWords { copy: copy_words(true), save: "Save", share: "Share", close: None, link: link("Link") },
    ];
    let needs = |f: &FooterWords| footer_width(f, &width);
    ways.iter().find(|f| needs(f) <= room).unwrap_or(&ways[ways.len() - 1]).clone()
}

/// How wide the footer's buttons are together, with their gaps.
fn footer_width(f: &FooterWords, width: &impl Fn(&str) -> f32) -> f32 {
    let right: Vec<&str> = [Some(f.copy), Some(f.save), Some(f.share), f.close].into_iter().flatten().collect();
    let right_w = right.iter().map(|w| width(w)).sum::<f32>() + FOOTER_GAP * (right.len() as f32 - 1.0);
    right_w + f.link.map_or(0.0, |l| FOOTER_SIDES_GAP + width(l))
}

/// How long "Copied!" stays on the footer's button after a copy (seconds).
const COPIED_FOR: f64 = 2.0;

#[cfg(test)]
#[test]
fn who_was_there_columns_drop_secondary_ones_when_narrow_and_never_go_negative() {
    for w in [240.0, 300.0, 360.0, 419.0, 420.0, 480.0, 560.0, 640.0] {
        let inner = w - 28.0;
        for (timed, reacted, pleased) in [(true, true, true), (true, false, false), (false, true, true), (false, false, false)] {
            let c = who_columns(w, inner, timed, reacted, pleased);
            for (name, v) in [("name", c.name_w), ("time", c.time_w), ("picks", c.picks_w), ("reacts", c.reacts_w), ("go", c.go_w), ("pleaser", c.pleaser_w)] {
                assert!(v >= 0.0, "{name} {v} at {w}");
            }
            let sum = c.name_w + c.time_w + c.picks_w + c.reacts_w + c.go_w + c.pleaser_w;
            assert!(sum <= inner + 0.01, "columns {sum} past {inner} at {w}");
            // The name's own rect (after the 24 px mark and its gaps) is never empty.
            assert!(c.name_w - 10.0 - 33.0 > 0.0, "names squeezed to {} at {w}", c.name_w);
            assert!(c.name_w >= WHO_NAME_MIN, "names {} under the least at {w}", c.name_w);
            if w < WHO_SECONDARY_FROM {
                assert_eq!((c.reacts_w, c.go_w, c.pleaser_w), (0.0, 0.0, 0.0), "secondary columns kept at {w}");
            }
        }
    }
    // The two widths asked about: 300 keeps time and picks only, 480 the lot.
    let narrow = who_columns(300.0, 272.0, true, true, true);
    assert_eq!((narrow.time_w, narrow.picks_w, narrow.reacts_w, narrow.go_w, narrow.pleaser_w), (82.0, 48.0, 0.0, 0.0, 0.0));
    let wide = who_columns(480.0, 452.0, true, true, true);
    assert!(wide.reacts_w > 0.0 && wide.go_w > 0.0 && wide.name_w >= WHO_NAME_MIN);
    // (At 480 the crowd pleaser would leave the names under their least: it goes first.)
    assert_eq!(wide.pleaser_w, 0.0);
    assert!(who_columns(640.0, 612.0, true, true, true).pleaser_w > 0.0);
    // The picture's card (600 points, 524 inside "Who was there"): the crowd pleaser
    // made narrower, the names keeping their least (they had 97 points, 54 for the
    // letters once the mark was in).
    let poster = who_columns(552.0, 524.0, true, true, true);
    assert!(poster.pleaser_w >= PLEASER_LEAST && poster.name_w >= WHO_NAME_MIN, "{poster:?}");
    assert!(poster.name_w + poster.time_w + poster.picks_w + poster.reacts_w + poster.go_w + PLEASER_GAP + poster.pleaser_w <= 524.0 + 0.01);
}

#[cfg(test)]
#[test]
fn the_recaps_footer_fits_its_width_and_says_what_copying_is_at() {
    // Roughly the footer's font: 6.5 px a letter, with the pill's padding.
    let width = |w: &str| w.chars().count() as f32 * 6.5 + 17.0;
    for card in [300.0, 340.0, 379.0, 380.0, 420.0, 480.0, 640.0] {
        let room = card - 2.0 * (PAD - 4.0);
        for state in [CopyState::Idle, CopyState::Copying, CopyState::Copied] {
            for link in [true, false] {
                let f = footer_words(room, link, state, width);
                assert!(footer_width(&f, &width) <= room, "{f:?} overflows {room} at {card}");
                assert_eq!(f.link.is_some(), link);
            }
        }
    }
    assert_eq!(footer_words(600.0, true, CopyState::Idle, width), FooterWords { copy: "Copy PNG", save: "Save PNG", share: "Share link", close: Some("Close"), link: Some("Copy party link") });
    assert_eq!(footer_words(600.0, false, CopyState::Copying, width).copy, "Copying\u{2026}");
    assert_eq!(footer_words(260.0, true, CopyState::Copied, width).copy, "Copied!");
    // Narrow: shorter words before anything goes.
    assert_eq!(footer_words(260.0, true, CopyState::Idle, width).link, Some("Link"));
}

#[cfg(test)]
#[test]
fn the_cards_picture_is_laid_out_whole_and_nothing_of_it_is_drawn() {
    // A window shorter than the card: its picture is still all of it, 1280 pixels wide
    // at twice the window's pixels to a point, and the frame it is made in draws
    // nothing more than it would have, nor is left at the picture's scale.
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let r = party_log::demo(&[], "rich", 1_700_000_000_000);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 300.0));
    for frame in 0..3 {
        let input = egui::RawInput { screen_rect: Some(screen), time: Some(frame as f64 * 0.1), ..Default::default() };
        let mut job = None;
        let mut out = ctx.run_ui(input, |ui| {
            ui.label("the window");
            job = Some(crate::poster::lay_out(ui.ctx(), &card_picture(r.clone())).0);
            assert_eq!(ui.ctx().pixels_per_point(), 1.0, "the window's scale is given back");
        });
        out.textures_delta.clear();
        let job = job.unwrap();
        assert_eq!(job.size[0], crate::poster::WIDTH_PX);
        assert_eq!(job.pixels_per_point, crate::poster::SCALE);
        assert!(job.size[1] as f32 > 2.0 * screen.height() * 2.0, "the card {:?} isn't whole", job.size);
        assert!(!job.primitives.is_empty());
        assert_eq!(out.pixels_per_point, 1.0);
        let drawn: Vec<Rect> = out.shapes.iter().map(|s| s.shape.visual_bounding_rect()).collect();
        assert!(drawn.iter().all(|b| b.width() < 200.0 && b.height() < 40.0), "something of the card reached the window: {drawn:?}");
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use crate::poster::guard;

    /// A party for the guards: the demo's, its people's names long and of every script.
    fn party(how: &str) -> Recap {
        let mut r = party_log::demo(&[], how, 1_765_400_000_000);
        r.name = Some("東京の夜 Ünïcødé — a name of 48 letters".chars().take(crate::along::MOST_TITLE).collect());
        r.stretch.host = "Nguyễn Thị Minh Anh".to_owned();
        for (i, (_, name)) in r.stretch.people.iter_mut().enumerate().skip(1) {
            *name = ["Alexandria Ocasio", "Сергей Прокофьев", "宇多田ヒカル", "Ólafur Arnalds", "Ελένη Καραΐνδρου"][i % 5].to_owned();
        }
        r
    }

    /// The recap's card as its picture has it (600 points) and in the window (the
    /// modal, 640 and 420 wide, the tracklist and the mix under it): no two texts
    /// written over each other, for a party rich in reactions, a crowd, and a small one.
    #[test]
    fn no_text_on_the_recap_is_written_over_another_on_its_picture_or_in_the_window() {
        for how in ["rich", "crowd", "small"] {
            let r = party(how);
            let night = night_of(&r);
            for (width, capture) in [(crate::poster::CARD, true), (WIDEST, false), (420.0, false)] {
                let texts = guard::drawn_whole(width, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    Card { r: &r, night: &night, width, capture }.show(ui);
                    if !capture {
                        after_card(ui, &r, width, false);
                    }
                });
                assert!(texts.len() > 20, "{how} {width}: drawn");
                let over = guard::overlaps(&texts);
                assert!(over.is_empty(), "{how}, {width} wide, picture {capture}: {over:#?}");
                // The site's mark is the picture's alone; and the picture never says
                // "Today", which is wrong the day after it is passed around.
                assert_eq!(texts.iter().any(|t| t.text == "noobify.xyz"), capture, "{how} {width}");
                if capture {
                    assert!(texts.iter().all(|t| !t.text.contains("Today")));
                }
            }
        }
    }

    /// "Who was there"'s columns are headed on the section's own line, over its panel,
    /// each heading on its column's edge; and the panel holds its rows alone, 8 points
    /// over the first and under the last. (The headings were on a strip of their own
    /// inside the panel, 36 points of it, empty at its left over the first name.) On
    /// the recap's picture as in the window: they are drawn by the same code.
    #[test]
    fn who_was_theres_columns_are_headed_on_its_own_line_over_a_panel_of_rows_alone() {
        use crate::stats_card::probe;
        const HEADS: [&str; 5] = ["Time in", "Picks", "Reacts", "Go-to", "Crowd pleaser"];
        for how in ["rich", "crowd", "small"] {
            let r = party(how);
            let night = night_of(&r);
            let n = night.rows.len();
            assert!(n >= 1, "{how}");
            for (width, capture) in [(crate::poster::CARD, true), (WIDEST, false), (420.0, false)] {
                let what = format!("{how}, {width} wide, picture {capture}");
                let shapes = probe::shapes(vec2(width, 6000.0), |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    Card { r: &r, night: &night, width, capture }.show(ui);
                });
                let texts = probe::texts(&shapes);
                let heading = texts.iter().find(|t| t.text == "Who was there").unwrap_or_else(|| panic!("{what}: no heading")).rect;
                // Its panel: the first tile under the heading, as wide as the card's inside.
                let panel = probe::leaves(&shapes)
                    .into_iter()
                    .filter_map(|(s, _)| match s {
                        egui::Shape::Rect(t) if (t.rect.width() - (width - 2.0 * PAD)).abs() <= 0.5 && t.rect.top() >= heading.bottom() - 1.0 => Some(t.rect),
                        _ => None,
                    })
                    .min_by(|a, b| a.top().total_cmp(&b.top()))
                    .unwrap_or_else(|| panic!("{what}: no panel"));
                // Rows alone: no strip for the headings in it, and none of them in it.
                assert!((panel.height() - (8.0 + n as f32 * 36.0 + 8.0)).abs() <= 0.5, "{what}: the panel is {} high for {n} rows", panel.height());
                assert!(panel.top() - heading.bottom() <= 12.0, "{what}: the panel {panel:?} is far under {heading:?}");
                let names: Vec<Rect> = texts.iter().filter(|t| panel.contains_rect(t.rect) && (t.rect.left() - (panel.left() + 14.0 + 24.0 + 9.0)).abs() <= 1.0).map(|t| t.rect).collect();
                assert_eq!(names.len(), n, "{what}: {names:?}");
                let (over, under) = (names[0].center().y - panel.top(), panel.bottom() - names[n - 1].center().y);
                assert!((over - 26.0).abs() <= 2.0 && (under - 26.0).abs() <= 2.0, "{what}: {over} over the first name's middle, {under} under the last's");
                // The headings: on the section's line (their letters stand where its do),
                // over the panel, clear of the section's heading.
                let heads: Vec<&probe::Text> = texts.iter().filter(|t| HEADS.contains(&t.text.as_str()) && t.rect.top() >= heading.top() - 30.0 && t.rect.bottom() <= panel.bottom()).collect();
                assert!(heads.iter().any(|t| t.text == "Picks"), "{what}: {heads:?}");
                if how == "rich" && width >= WIDEST {
                    assert_eq!(heads.len(), 5, "{what}: every column is headed: {heads:?}");
                }
                for t in &heads {
                    assert!(t.whole && t.rect.bottom() <= panel.top() + 0.5, "{what}: {:?} at {:?} isn't over the panel {panel:?}", t.text, t.rect);
                    assert!((t.rect.bottom() - heading.bottom()).abs() <= 3.0 && t.rect.top() >= heading.top() - 0.5, "{what}: {:?} at {:?} isn't on the heading's line {heading:?}", t.text, t.rect);
                    assert!(t.rect.left() >= heading.right() + 12.0, "{what}: {:?} at {:?} is on the heading {heading:?}", t.text, t.rect);
                }
                // Each on its column's edge: the figures under it end where it ends.
                for of in ["Time in", "Picks", "Reacts"] {
                    let Some(head) = heads.iter().find(|t| t.text == of) else { continue };
                    let under = texts.iter().filter(|t| panel.contains_rect(t.rect) && (t.rect.right() - head.rect.right()).abs() <= 0.5).count();
                    assert_eq!(under, n, "{what}: {of} ends at {}, over {under} of {n} figures", head.rect.right());
                }
                // (The reactions' is over their middle, the crowd pleaser's where its cover starts.)
                if let (Some(reacts), Some(go)) = (heads.iter().find(|t| t.text == "Reacts"), heads.iter().find(|t| t.text == "Go-to")) {
                    assert!((go.rect.center().x - (reacts.rect.right() + 26.0)).abs() <= 0.75, "{what}: {go:?} after {reacts:?}");
                    if let Some(pleaser) = heads.iter().find(|t| t.text == "Crowd pleaser") {
                        assert!((pleaser.rect.left() - (reacts.rect.right() + 52.0 + PLEASER_GAP)).abs() <= 0.75 && pleaser.rect.right() <= panel.right() - 14.0, "{what}: {pleaser:?}");
                    }
                }
            }
        }
    }

    /// The picture's date is whole, year and all, beside its times; the window's says
    /// this year's dates without it.
    #[test]
    fn the_recaps_picture_dates_itself_whole() {
        // A party that ended an hour ago: this year's, whose year the window leaves out.
        let ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 - 3_600_000;
        let r = party_log::demo(&[], "rich", ago);
        let night = night_of(&r);
        let year = crate::stats::civil(crate::stats::day_of(r.stretch.start / 1000)).0.to_string();
        let texts = guard::drawn_whole(crate::poster::CARD, |ui| {
            Card { r: &r, night: &night, width: crate::poster::CARD, capture: true }.show(ui);
        });
        assert!(texts.iter().any(|t| t.text.contains("Hosted by") && t.text.contains(&year)), "{:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
    }

    /// The "+N" disc for the people not shown, and a mark's letter, read at 4.5:1 at
    /// least on Clear, Dark and Light (the disc's was 2:1 on Clear; a letter's 3.94).
    #[test]
    fn the_more_disc_and_a_marks_letter_read_on_every_theme() {
        for (name, p) in guard::palettes() {
            let (fill, ink) = more_chip(&p);
            assert!(theme::contrast(ink, fill) >= theme::TEXT_CONTRAST, "{name}: +N at {:.2}:1", theme::contrast(ink, fill));
            for who in ["You", "Jules", "Mara", "Wren", "Nia", "Óscar", "Theo", "Ana", "Bo", "Cy", "Dee", "Eve", "宇多田", "Сергей", "Kay", "Lux"] {
                let (fill, ink) = mark_colours(&p, who);
                assert!(theme::contrast(ink, fill) >= theme::TEXT_CONTRAST, "{name}: {who}'s letter at {:.2}:1", theme::contrast(ink, fill));
            }
            let ink = crate::views::initial_ink(&p);
            assert!(theme::contrast(ink, p.accent.to_opaque()) >= theme::TEXT_CONTRAST, "{name}: a picture-less face's letter");
        }
    }

    /// The highlights say who a song is by (they said its title alone), and the peak says
    /// what was playing.
    #[test]
    fn the_recaps_highlights_say_who_a_song_is_by() {
        let r = party("rich");
        let night = night_of(&r);
        let texts = guard::drawn_whole(WIDEST, |ui| {
            Card { r: &r, night: &night, width: WIDEST, capture: false }.show(ui);
        });
        let bys = texts.iter().filter(|t| t.text.starts_with(" \u{b7} ")).count();
        assert!(bys >= 3, "{:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
        // A "·" is never left hanging: whatever ends in one has more written straight after.
        for t in texts.iter().filter(|t| t.text.trim_end().ends_with('\u{b7}')) {
            assert!(texts.iter().any(|n| (n.rect.left() - t.rect.right()).abs() < 2.0 && (n.rect.center().y - t.rect.center().y).abs() < 4.0), "{:?} left hanging", t.text);
        }
    }

    /// A skip (heard under 30 s, the last song aside) is in none of the card's songs:
    /// not its chapters' counts or covers, not what it opened or closed with.
    #[test]
    fn a_skip_is_in_none_of_the_cards_songs() {
        let mut r = party("small");
        let n = r.stretch.plays.len();
        assert!(n >= 4, "{n}");
        // The first song and one in the middle were skipped, each a song of its own.
        for i in [0, n / 2] {
            let play = &mut r.stretch.plays[i];
            play.heard = 9_000;
            play.track.name = format!("Skipped Song {i}");
            play.key = format!("youtube:skipped{i}");
        }
        r.stretch.reactions.retain(|x| x.play != 0 && x.play != n / 2);
        let night = night_of(&r);
        let counted = r.stretch.counted_len();
        assert_eq!(counted, n - 2);
        let songs: usize = night.chapters.iter().map(|c| (c.from..c.to).filter(|&i| r.stretch.counted(i)).count()).sum();
        assert_eq!(songs, counted, "the chapters' songs are the card's");
        for capture in [true, false] {
            let texts = guard::drawn_whole(crate::poster::CARD, |ui| {
                Card { r: &r, night: &night, width: crate::poster::CARD, capture }.show(ui);
            });
            let all: Vec<&String> = texts.iter().map(|t| &t.text).collect();
            assert!(all.iter().all(|t| !t.contains("Skipped Song")), "{all:?}");
            let said: usize = all.iter().filter_map(|t| t.split(' ').next().filter(|_| t.ends_with(" song") || t.ends_with(" songs") || t.contains(" songs \u{b7}") || t.contains(" song \u{b7}")).and_then(|d| d.parse::<usize>().ok())).sum();
            assert_eq!(said, counted, "the chapters say {said} songs of {counted}: {all:?}");
        }
    }
}
