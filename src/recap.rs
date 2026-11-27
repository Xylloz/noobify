//! The recap of a listening party, shown as this noobify's time in it ends (see
//! `party_log`), and again from "Past parties" in the party's view: a party's own
//! Wrapped. Its card (the part that copies as a picture) has who was there, how long,
//! the figures, the DJ and everyone's picks, the party's anthem and its moments; under
//! it, every song in the order it played, and the party's mix, which opens as a list
//! of its own to play, download or save.
//!
//! Everything on it is of this PC alone: the recap is kept here and nowhere else.

use crate::party_log::{self, Person, Recap, Stretch};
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
            let p = pal();
            let fill = if who.name == "You" { p.accent } else { lively(theme::tint(&who.name)) };
            ui.painter().circle_filled(rect.center(), rect.width() / 2.0, fill);
            let letter: String = who.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
            let ink = if luma(fill) > 0.55 { Color32::from_gray(24) } else { Color32::WHITE };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(rect.width() * 0.46, theme::bold()), ink);
        }
    }
}

/// A placeholder's colour made bolder: `tint` is meant to sit quietly behind an icon.
fn lively(c: Color32) -> Color32 {
    let p = pal();
    if p.light() { c.lerp_to_gamma(Color32::from_gray(90), 0.25) } else { c.lerp_to_gamma(Color32::WHITE, 0.22) }
}

fn luma(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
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
/// blurred and pulled towards the theme's background, made off the UI thread. `None`
/// until made, and for a party with no covers to read.
fn backdrop(ctx: &egui::Context, r: &Recap) -> Option<egui::TextureHandle> {
    enum State {
        Making,
        Made(Option<egui::ColorImage>),
        Shown(Option<egui::TextureHandle>),
    }
    static MADE: Mutex<Vec<((u64, [u8; 4]), State)>> = Mutex::new(Vec::new());
    let p = pal();
    let key = (r.id(), p.bg.to_array());
    let mut made = MADE.lock().unwrap();
    let Some(at) = made.iter().position(|(k, _)| *k == key) else {
        made.truncate(7);
        made.insert(0, (key, State::Making));
        let mut covers: Vec<String> = Vec::new();
        for play in &r.stretch.plays {
            if let Some(art) = art_of(play).filter(|a| !covers.contains(a)) {
                covers.push(art);
            }
        }
        let ctx = ctx.clone();
        crate::pool::spawn(move || {
            let image = collage(&covers, p.bg, p.light());
            if let Some((_, s)) = MADE.lock().unwrap().iter_mut().find(|(k, _)| *k == key) {
                *s = State::Made(image);
            }
            ctx.request_repaint();
        });
        return None;
    };
    let state = &mut made[at].1;
    if let State::Made(image) = state {
        let texture = image.take().map(|i| ctx.load_texture(format!("party-recap-{}", key.0), i, egui::TextureOptions::LINEAR));
        *state = State::Shown(texture);
    }
    match state {
        State::Shown(t) => t.clone(),
        _ => None,
    }
}

/// Up to four covers side by side, blurred into one wash of their colours and pulled
/// towards `bg`; `None` when none can be read.
fn collage(covers: &[String], bg: Color32, light: bool) -> Option<egui::ColorImage> {
    const SIDE: u32 = 96;
    let pics: Vec<image::RgbImage> = covers
        .iter()
        .filter_map(|url| {
            let bytes = crate::art::picture(url).ok()?;
            let img = image::load_from_memory(&bytes).ok()?.to_rgb8();
            Some(image::imageops::resize(&img, SIDE, SIDE, image::imageops::FilterType::Triangle))
        })
        .take(4)
        .collect();
    if pics.is_empty() {
        return None;
    }
    let mut strip = image::RgbImage::new(SIDE * 4, SIDE);
    for i in 0..4 {
        image::imageops::replace(&mut strip, &pics[i % pics.len()], (i as u32 * SIDE) as i64, 0);
    }
    let blurred = image::imageops::blur(&strip, 14.0);
    let keep = if light { 0.42 } else { 0.55 };
    let base = bg.to_array();
    let mut pixels = blurred.into_raw();
    for px in pixels.chunks_exact_mut(3) {
        for (c, b) in px.iter_mut().zip(base) {
            *c = (*c as f32 * keep + b as f32 * (1.0 - keep)) as u8;
        }
    }
    Some(egui::ColorImage::from_rgb([(SIDE * 4) as usize, SIDE as usize], &pixels))
}

/// The wash at the top of the card: `texture` (the covers) or else `colour`, over
/// `rect`, fading out towards its bottom; its top corners rounded by `round`, as the
/// card's are.
fn wash(rect: Rect, round: f32, texture: Option<egui::TextureId>, colour: Color32) -> egui::Shape {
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
enum Did {
    Close,
    /// Play the songs heard from this play on (an index of `Stretch::plays`).
    Play(usize),
    OpenMix,
    CopyImage,
    CopyLink,
}

/// The card's picture in the making: the card's shapes, tessellated, for the next
/// painting to draw into a framebuffer of their own, which nobody sees (`take`).
struct Job {
    primitives: Vec<egui::ClippedPrimitive>,
    /// In pixels.
    size: [u32; 2],
    pixels_per_point: f32,
}

/// The picture asked for, until a painting takes it.
static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// The picture made (or why it couldn't be), until the recap hands it on.
static TAKEN: Mutex<Option<Result<egui::ColorImage, String>>> = Mutex::new(None);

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
        let link = party_log::link(id);
        let copying_id = egui::Id::unique("party-recap-copying");
        let copying: bool = ctx.data(|d| d.get_temp(copying_id)).unwrap_or(false);
        let mut did: Option<Did> = None;

        let frame = egui::Frame::new()
            .fill(p.bg.to_opaque())
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(16.0)
            .shadow(egui::Shadow { offset: [0, 10], blur: 34, spread: 0, color: Color32::from_black_alpha(120) });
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
                let card = Card { r: &r, width, capture: false };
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
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(PAD - 4.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            row.spacing_mut().item_spacing.x = 8.0;
            if pill(&mut row, "Copy image", true, "Copy the recap's card as a picture, to paste to friends") {
                did = Some(Did::CopyImage);
            }
            if pill(&mut row, "Close", false, "Close the recap. It stays under Past parties in the party's view\tEsc") {
                did = Some(Did::Close);
            }
            if link.is_some() {
                let mut left = row.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(PAD - 4.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                if pill(&mut left, "Copy party link", false, "The party is still on: copy its invite to come back (the host lets you in)") {
                    did = Some(Did::CopyLink);
                }
            }
        });
        if modal.should_close() && !copying {
            did = Some(Did::Close);
        }

        // The card's picture: drawn by the painting, off the screen, and handed on
        // once made. Nothing of it is drawn on the window.
        if copying {
            match TAKEN.lock().unwrap().take() {
                Some(made) => {
                    ctx.data_mut(|d| d.remove::<bool>(copying_id));
                    let said = match made {
                        Ok(image) => give_picture(ctx, image),
                        Err(e) => {
                            log::warn!("the recap's picture: {e}");
                            "Couldn't make the recap's picture".to_owned()
                        }
                    };
                    self.toast = Some((std::time::Instant::now(), said));
                }
                None => {
                    // (Asked of every painting until one takes it: a frame can be
                    // left unpainted, or its pass discarded.)
                    ask_painting(ctx, modal.response.layer_id, screen);
                    ctx.request_repaint();
                }
            }
        }

        match did {
            Some(Did::Close) => party_log::show(None),
            Some(Did::Play(i)) => self.play_party(&r.stretch, i),
            Some(Did::OpenMix) => {
                party_log::show(None);
                self.open(ctx, Nav::YouTube(mix_link(id)));
            }
            Some(Did::CopyImage) if !copying => {
                *TAKEN.lock().unwrap() = None;
                *JOB.lock().unwrap() = Some(card_job(ctx, &r, width.max(520.0)));
                ctx.data_mut(|d| d.insert_temp(copying_id, true));
                ctx.request_repaint();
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

/// The card laid out whole, at `width`, where nothing is drawn of it: on a layer of its
/// own whose shapes are taken out before the frame ends, tessellated for its picture.
fn card_job(ctx: &egui::Context, r: &Recap, width: f32) -> Job {
    let id = egui::Id::unique("party-recap-picture");
    let layer = egui::LayerId::new(egui::Order::Background, id);
    let room = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 1.0e6));
    let mut ui = Ui::new(ctx.clone(), id, egui::UiBuilder::new().layer_id(layer).max_rect(room));
    ui.set_width(width);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let back = ui.painter().add(egui::Shape::Noop);
    Card { r, width, capture: true }.show(&mut ui);
    let card = ui.min_rect();
    ui.painter().set(back, egui::Shape::rect_filled(card, 16.0, pal().bg.to_opaque()));
    drop(ui);
    let shapes: Vec<egui::epaint::ClippedShape> = ctx
        .graphics_mut(|g| std::mem::take(g.entry(layer)))
        .all_entries()
        .map(|s| egui::epaint::ClippedShape { clip_rect: s.clip_rect.intersect(card), ..s.clone() })
        .collect();
    let pixels_per_point = ctx.pixels_per_point();
    let size = [(card.right() * pixels_per_point).round() as u32, (card.bottom() * pixels_per_point).round() as u32];
    Job { primitives: ctx.tessellate(shapes, pixels_per_point), size, pixels_per_point }
}

/// Asks this frame's painting to make the picture waiting in `JOB`: a callback on the
/// recap's own layer, a point big, that draws nothing on the window.
fn ask_painting(ctx: &egui::Context, layer: egui::LayerId, screen: Rect) {
    if JOB.lock().unwrap().is_none() {
        return;
    }
    let waker = ctx.clone();
    let callback = eframe::egui_glow::CallbackFn::new(move |_, painter| {
        let Some(job) = JOB.lock().unwrap().take() else { return };
        *TAKEN.lock().unwrap() = Some(take(painter, &job));
        waker.request_repaint();
    });
    let rect = Rect::from_min_size(screen.min, vec2(1.0, 1.0));
    ctx.layer_painter(layer).add(egui::PaintCallback { rect, callback: Arc::new(callback) });
}

/// Draws a job's card into a framebuffer of its own (see-through around its rounded
/// corners) and reads it back. It is drawn by a painter of its own, lent the window's
/// painter's textures (the fonts, the covers, the faces), so it comes out as the window
/// draws it; the window's framebuffer is bound again after.
fn take(main: &eframe::egui_glow::Painter, job: &Job) -> Result<egui::ColorImage, String> {
    use eframe::glow::{self, HasContext};
    use std::mem::ManuallyDrop;
    thread_local! {
        // (Kept for the run and never destroyed: the textures it is lent are the window's.)
        static OURS: std::cell::RefCell<Option<ManuallyDrop<eframe::egui_glow::Painter>>> = const { std::cell::RefCell::new(None) };
    }
    let [w, h] = job.size;
    if w == 0 || h == 0 || w.max(h) as usize > main.max_texture_side() {
        return Err(format!("a {w}x{h} picture is more than this GPU draws"));
    }
    let gl = main.gl();
    OURS.with_borrow_mut(|ours| {
        if ours.is_none() {
            *ours = Some(ManuallyDrop::new(eframe::egui_glow::Painter::new(gl.clone(), "", None, true).map_err(|e| e.to_string())?));
        }
        let ours = ours.as_mut().unwrap();
        for p in &job.primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = &p.primitive
                && let Some(native) = main.texture(mesh.texture_id)
                && ours.texture(mesh.texture_id) != Some(native)
            {
                ours.replace_native_texture(mesh.texture_id, native);
            }
        }
        unsafe {
            let target = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(target));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.bind_texture(glow::TEXTURE_2D, None);
            let fbo = match gl.create_framebuffer() {
                Ok(f) => f,
                Err(e) => {
                    gl.delete_texture(target);
                    return Err(e);
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target), 0);
            let made = if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, w as i32, h as i32);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                ours.paint_primitives(job.size, job.pixels_per_point, &job.primitives);
                Ok(ours.read_screen_rgba(job.size))
            } else {
                Err("its framebuffer couldn't be made".to_owned())
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, main.intermediate_fbo());
            gl.delete_framebuffer(fbo);
            gl.delete_texture(target);
            made
        }
    })
}

/// The card's picture goes on the clipboard; or, in a test run (which never touches
/// this PC's clipboard), to `recap-picture.png` beside the settings. What to say of it.
fn give_picture(ctx: &egui::Context, image: egui::ColorImage) -> String {
    if crate::offscreen() {
        let path = crate::config::dir().join("recap-picture.png");
        let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        let saved = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes).map(|i| i.save(&path));
        return match saved {
            Some(Ok(())) => "Recap copied as a picture (a test run: saved beside the settings)".to_owned(),
            _ => "Couldn't make the recap's picture".to_owned(),
        };
    }
    ctx.copy_image(image);
    "Recap copied as a picture: paste it to your friends".to_owned()
}

/// The recap's card: the part that is copied as a picture.
struct Card<'a> {
    r: &'a Recap,
    width: f32,
    /// Drawn for its picture: no buttons on it.
    capture: bool,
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
            if let Some(d) = self.dj_and_anthem(ui) {
                did = Some(d);
            }
            self.moments(ui);
            ui.add_space(14.0);
            // Whose it is, for a picture passed around.
            let (foot, _) = ui.allocate_exact_size(vec2(inner, 16.0), Sense::hover());
            let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), -1);
            ui.painter().text(foot.left_center(), Align2::LEFT_CENTER, format!("Listening party \u{b7} {day}"), FontId::proportional(11.0), p.dim.gamma_multiply(0.8));
            ui.painter().text(foot.right_center(), Align2::RIGHT_CENTER, "noobify", FontId::new(12.0, theme::bold()), p.accent.gamma_multiply(0.9));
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

    /// The title, the host and the day, the people and how long they were together.
    /// True when its close button was pressed.
    fn hero(&self, ui: &mut Ui) -> bool {
        let p = pal();
        let s = &self.r.stretch;
        let w = ui.available_width();
        let mut closed = false;
        let (head, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
        font_in(ui, head.with_max_x(head.right() - 40.0), "Party recap", FontId::new(28.0, theme::bold()), p.text);
        if !self.capture {
            let x = Rect::from_center_size(pos2(head.right() - 14.0, head.center().y), vec2(30.0, 30.0));
            let resp = ui.interact(x, ui.scope_id().with("close"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Close\tEsc");
            if resp.hovered() {
                ui.painter().circle_filled(x.center(), 15.0, p.hover);
            }
            icon_at(ui, x.center(), "\u{f00d}", 14.0, if resp.hovered() { p.text } else { p.dim });
            closed = resp.clicked();
        }
        // Whose party, and when.
        let host = if s.hosted || s.me == crate::along::HOST || (!s.host_id.is_empty() && s.host_id == s.me) { "you".to_owned() } else if s.host.is_empty() { "a friend".to_owned() } else { s.host.clone() };
        let day = crate::stats::short_day(crate::stats::day_of(s.start / 1000), crate::stats::day_of(crate::now_secs()));
        let named = self.r.name.as_ref().filter(|n| !n.trim().is_empty()).map(|n| format!("\u{201c}{}\u{201d} \u{b7} ", n.trim())).unwrap_or_default();
        let (sub, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        text_in(ui, sub, &format!("{named}Hosted by {host} \u{b7} {day}"), 13.5, p.dim);
        ui.add_space(16.0);

        // The people, side by side, and how long they were together.
        let everyone = s.everyone();
        let (row, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
        let side = 42.0;
        let step = 32.0;
        let room = ((w * 0.55 - side) / step).floor().max(1.0) as usize + 1;
        let more = everyone.len() + s.unnamed;
        let shown = if more > room { room - 1 } else { more.min(everyone.len()) };
        let mut x = row.left();
        for who in everyone.iter().take(shown) {
            let at = Rect::from_min_size(pos2(x, row.center().y - side / 2.0), vec2(side, side));
            ui.painter().circle_filled(at.center(), side / 2.0 + 2.5, p.bg.to_opaque());
            mark(ui, at, s, who);
            ui.interact(at, ui.scope_id().with(("face", &who.id)), Sense::hover()).on_hover_text(&who.name);
            x += step;
        }
        if more > shown {
            let at = Rect::from_min_size(pos2(x, row.center().y - side / 2.0), vec2(side, side));
            ui.painter().circle_filled(at.center(), side / 2.0 + 2.5, p.bg.to_opaque());
            ui.painter().circle_filled(at.center(), side / 2.0, p.hover.to_opaque());
            ui.painter().text(at.center(), Align2::CENTER_CENTER, format!("+{}", more - shown), FontId::new(14.0, theme::bold()), p.text);
            x += step;
        }
        let words = Rect::from_min_max(pos2(x + side - step + 14.0, row.top()), row.max);
        font_in(ui, words.with_max_y(row.center().y + 1.0), &format!("{} together", crate::stats::length(s.length())), FontId::new(17.0, theme::bold()), p.text);
        let with = match party_log::with_names(&s.others()) {
            Some(names) => format!("You, {names}"),
            None => "Just you".to_owned(),
        };
        text_in(ui, words.with_min_y(row.center().y + 2.0), &with, 12.5, p.dim);
        closed
    }

    /// The party in four figures, as tiles (the stats card's).
    fn figures(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let n = s.plays.len();
        let people = s.people_count();
        let mut figures = vec![
            ("\u{f017}", "Together", crate::stats::length(s.length())),
            ("\u{f001}", if n == 1 { "Song" } else { "Songs" }, n.to_string()),
            ("\u{f0c0}", if people == 1 { "Person" } else { "People" }, people.to_string()),
        ];
        // (A recap kept before reactions were has no count of them: not a zero.)
        if s.reacts_kept {
            figures.push(("\u{f118}", "Reactions", s.reactions_total().to_string()));
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let gap = 10.0;
        // Each as wide as its figure needs, what is left shared out evenly: a length
        // ("1 h 23 min") needs more than a count.
        let big = FontId::new(19.0, theme::bold());
        let needs: Vec<f32> = figures.iter().map(|(_, label, value)| (width_of(ui, value, &big)).max(width_of(ui, label, &FontId::proportional(11.5)) + 16.0) + 24.0).collect();
        let room = row.width() - gap * (figures.len() - 1) as f32;
        let spare = (room - needs.iter().sum::<f32>()) / figures.len() as f32;
        let widths: Vec<f32> = if spare >= 0.0 { needs.iter().map(|n| n + spare).collect() } else { vec![room / figures.len() as f32; figures.len()] };
        let mut x = row.left();
        for (i, (icon, label, value)) in figures.iter().enumerate() {
            let tile = Rect::from_min_size(pos2(x, row.top()), vec2(widths[i], row.height()));
            x += widths[i] + gap;
            ui.painter().rect_filled(tile, 12.0, p.hover.gamma_multiply(0.6));
            let inner = tile.shrink2(vec2(12.0, 10.0));
            icon_at(ui, pos2(inner.left() + 5.0, inner.top() + 6.0), icon, 10.5, p.accent);
            text_in(ui, Rect::from_min_max(pos2(inner.left() + 16.0, inner.top() - 1.0), pos2(inner.right(), inner.top() + 13.0)), label, 11.5, p.dim);
            font_in(ui, Rect::from_min_max(pos2(inner.left(), inner.top() + 17.0), inner.max), value, big.clone(), p.text);
        }
    }

    /// The DJ and everyone's picks beside the party's anthem (one under the other when
    /// the card is narrow).
    fn dj_and_anthem(&self, ui: &mut Ui) -> Option<Did> {
        let w = ui.available_width();
        let side = w >= 540.0;
        let col = if side { (w - 18.0) / 2.0 } else { w };
        let mut did = None;
        let top = ui.cursor().min;
        let left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(col, 2000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        let mut left = left;
        left.spacing_mut().item_spacing = vec2(0.0, 0.0);
        self.dj(&mut left);
        let left_h = left.min_rect().height();
        let at = if side { pos2(top.x + col + 18.0, top.y) } else { pos2(top.x, top.y + left_h + 6.0) };
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(col, 2000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        right.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.anthem(&mut right) {
            did = self.r.stretch.anthem().map(|a| Did::Play(a.play));
        }
        let right_h = right.min_rect().height();
        let tall = if side { left_h.max(right_h) } else { left_h + 6.0 + right_h };
        ui.allocate_exact_size(vec2(w, tall), Sense::hover());
        did
    }

    /// Who picked the most, then everyone's picks as bars.
    fn dj(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let w = ui.available_width();
        label(ui, "The DJ");
        let total = s.plays.len();
        let (row, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
        match s.dj() {
            Some((djs, n)) => {
                let side = 52.0;
                let mut x = row.left();
                for who in djs.iter().take(3) {
                    let at = Rect::from_min_size(pos2(x, row.center().y - side / 2.0), vec2(side, side));
                    ui.painter().circle_filled(at.center(), side / 2.0 + 3.0, p.bg.to_opaque());
                    ui.painter().circle_stroke(at.center(), side / 2.0 + 1.5, Stroke::new(2.0, p.accent));
                    mark(ui, at, s, who);
                    x += side * 0.62;
                }
                // Headphones on the DJ.
                let badge = pos2(x + side * 0.38 - 8.0, row.center().y + side / 2.0 - 8.0);
                ui.painter().circle_filled(badge, 11.0, p.accent);
                icon_at(ui, badge, "\u{f025}", 11.0, p.bg.to_opaque());
                let words = Rect::from_min_max(pos2(x + side * 0.38 + 14.0, row.top()), row.max);
                // Those tied, by first names when all of theirs is more than fits.
                let font = FontId::new(18.0, theme::bold());
                let mut name = if djs.len() == 1 { djs[0].name.clone() } else { and_names(&djs) };
                if djs.len() > 1 && width_of(ui, &name, &font) > words.width() {
                    let first: Vec<Person> = djs.iter().map(|w| Person { id: w.id.clone(), name: w.name.split_whitespace().next().unwrap_or(&w.name).to_owned() }).collect();
                    name = and_names(&first);
                    // (Too many even so: the bars below say who.)
                    if width_of(ui, &name, &font) > words.width() {
                        name = format!("A {}-way tie", djs.len());
                    }
                }
                font_in(ui, words.with_max_y(row.center().y + 1.0), &name, font, p.text);
                let share = (n as f32 * 100.0 / total.max(1) as f32).round();
                let sub = if djs.len() == 1 { format!("{} of {} \u{b7} {share}%", plural(n as u64, "pick", "picks"), plural(total as u64, "song", "songs")) } else { format!("Tied at {} each", plural(n as u64, "pick", "picks")) };
                text_in(ui, words.with_min_y(row.center().y + 2.0), &sub, 12.5, p.dim);
            }
            None => {
                text_in(ui, row, "Nobody picked a song here", 13.0, p.dim);
            }
        }
        ui.add_space(8.0);
        // Everyone, as bars: the most the longest, those who picked none too.
        let mut picks = s.pickers();
        for who in s.everyone() {
            if !picks.iter().any(|t| t.who.name == who.name) {
                picks.push(party_log::Tally { who, n: 0 });
            }
        }
        let top = picks.first().map_or(1, |t| t.n.max(1)) as f32;
        for t in &picks {
            let (row, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            let at = Rect::from_center_size(pos2(row.left() + 10.0, row.center().y), vec2(20.0, 20.0));
            mark(ui, at, s, &t.who);
            let name_w = (w * 0.34).min(120.0);
            text_in(ui, Rect::from_min_max(pos2(at.right() + 8.0, row.top()), pos2(at.right() + 8.0 + name_w, row.bottom())), &t.who.name, 12.5, p.text);
            let track = Rect::from_min_max(pos2(at.right() + 14.0 + name_w, row.center().y - 3.5), pos2(row.right() - 26.0, row.center().y + 3.5));
            ui.painter().rect_filled(track, 3.5, p.hover);
            if t.n > 0 {
                let fill = Rect::from_min_size(track.min, vec2((track.width() * t.n as f32 / top).max(7.0), track.height()));
                ui.painter().rect_filled(fill, 3.5, if t.who.name == "You" { p.accent2 } else { p.accent });
            }
            ui.painter().text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, t.n.to_string(), FontId::monospace(12.0), p.dim);
        }
    }

    /// The song of the party, on a tile. True when it was clicked (to play it).
    fn anthem(&self, ui: &mut Ui) -> bool {
        let p = pal();
        let s = &self.r.stretch;
        let w = ui.available_width();
        let Some(a) = s.anthem() else {
            label(ui, "Party anthem");
            let (row, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            text_in(ui, row, "No songs played while you were in it", 13.0, p.dim);
            return false;
        };
        let play = &s.plays[a.play];
        // With no reactions, it is the song heard longest, and says so.
        let reacted = a.reactions > 0;
        label(ui, if reacted { "Party anthem" } else { "Played longest" });
        let tall = (w * 0.5).clamp(150.0, 210.0);
        let (tile, resp) = ui.allocate_exact_size(vec2(w, tall), if self.capture || play.mix.is_none() { Sense::hover() } else { Sense::click() });
        let resp = if play.mix.is_some() && !self.capture { resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play it") } else { resp };
        ui.painter().rect_filled(tile, 14.0, p.hover.gamma_multiply(if resp.hovered() { 0.9 } else { 0.6 }));
        let inner = tile.shrink(12.0);
        let side = (inner.height() - 44.0).min(inner.width() * 0.5);
        let art = Rect::from_min_size(inner.min, vec2(side, side));
        cover(ui, art, art_of(play).as_deref(), 10.0, &play.track.name, Kind::Album);
        // Its emoji and how many, or how long it was heard, beside the cover.
        let beside = Rect::from_min_max(pos2(art.right() + 12.0, art.top()), pos2(inner.right(), art.bottom()));
        if reacted {
            let big = (beside.width() * 0.62).min(side * 0.56).min(56.0);
            let at = Rect::from_center_size(pos2(beside.center().x, beside.center().y - 12.0), vec2(big, big));
            if let Some(e) = &a.emoji {
                crate::reactions::draw(ui, at, e);
            }
            ui.painter().text(pos2(beside.center().x, at.bottom() + 12.0), Align2::CENTER_CENTER, format!("\u{d7}{}", a.reactions), FontId::new(17.0, theme::bold()), p.text);
            ui.painter().text(pos2(beside.center().x, at.bottom() + 30.0), Align2::CENTER_CENTER, if a.reactions == 1 { "reaction" } else { "reactions" }, FontId::proportional(11.0), p.dim);
        } else {
            icon_at(ui, pos2(beside.center().x, beside.center().y - 14.0), "\u{f017}", 22.0, p.accent);
            ui.painter().text(pos2(beside.center().x, beside.center().y + 14.0), Align2::CENTER_CENTER, crate::stats::length(a.heard), FontId::new(15.0, theme::bold()), p.text);
            ui.painter().text(pos2(beside.center().x, beside.center().y + 31.0), Align2::CENTER_CENTER, "heard", FontId::proportional(11.0), p.dim);
        }
        let words = Rect::from_min_max(pos2(inner.left(), art.bottom() + 6.0), inner.max);
        font_in(ui, words.with_max_y(words.top() + 20.0), &play.track.name, FontId::new(14.5, theme::bold()), p.text);
        let who = Person { id: play.by.clone(), name: s.name_of(&play.by) };
        let sub = if play.track.artists.is_empty() { format!("picked by {}", called(&who)) } else { format!("{} \u{b7} picked by {}", play.track.artists, called(&who)) };
        text_in(ui, Rect::from_min_max(pos2(words.left(), words.top() + 20.0), words.max), &sub, 12.0, p.dim);
        resp.clicked()
    }

    /// The party's moments: the emoji of the night, who reacted most, its top artist;
    /// and the songs it opened and closed with.
    fn moments(&self, ui: &mut Ui) {
        let p = pal();
        let s = &self.r.stretch;
        let w = ui.available_width();
        // Each: what it is, a picture, the thing, and a count.
        enum Pic {
            Emoji(String),
            Person(Person),
            Art(Option<String>, String),
        }
        let mut tiles: Vec<(&str, Pic, String, String)> = Vec::new();
        if let Some((emoji, n)) = s.emoji_of_the_night() {
            tiles.push(("Emoji of the night", Pic::Emoji(emoji.clone()), crate::reactions::called(&emoji).to_owned(), format!("\u{d7}{n}")));
        }
        if let Some((who, n)) = s.top_reactors() {
            let name = if who.len() == 1 { who[0].name.clone() } else { and_names(&who) };
            let count = if who.len() == 1 { plural(n as u64, "reaction", "reactions") } else { format!("{n} each") };
            tiles.push(("Reacted the most", Pic::Person(who[0].clone()), name, count));
        }
        if let Some((artist, n)) = s.top_artist() {
            // Their picture when Stats has it already; else a cover of theirs.
            let lead = |p: &&party_log::Play| crate::stats::first_artist(&p.track).eq_ignore_ascii_case(&artist);
            let art = crate::stats::known_face(&artist).or_else(|| demo_portrait(s, &artist)).or_else(|| s.plays.iter().filter(lead).find_map(art_of));
            tiles.push(("Top artist", Pic::Art(art, artist.clone()), artist.clone(), plural(n as u64, "song", "songs")));
        }
        let strip = s.plays.first().zip(s.plays.last());
        if tiles.is_empty() && strip.is_none() {
            return;
        }
        ui.add_space(18.0);
        label(ui, "Moments");
        if !tiles.is_empty() {
            let gap = 10.0;
            let tw = (w - gap * (tiles.len() - 1) as f32) / tiles.len() as f32;
            let (row, _) = ui.allocate_exact_size(vec2(w, 100.0), Sense::hover());
            for (i, (what, pic, thing, count)) in tiles.iter().enumerate() {
                let tile = Rect::from_min_size(row.min + vec2(i as f32 * (tw + gap), 0.0), vec2(tw, row.height()));
                ui.painter().rect_filled(tile, 12.0, p.hover.gamma_multiply(0.6));
                let inner = tile.shrink(12.0);
                let side = 38.0;
                let at = Rect::from_min_size(inner.min, vec2(side, side));
                match pic {
                    Pic::Emoji(e) => crate::reactions::draw(ui, at.shrink(1.0), e),
                    Pic::Person(who) => mark(ui, at, s, who),
                    Pic::Art(art, seed) => cover(ui, at, art.as_deref(), side / 2.0, seed, Kind::Artist),
                }
                let count_w = width_of(ui, count, &FontId::new(14.0, theme::bold()));
                ui.painter().text(pos2(inner.right(), at.center().y), Align2::RIGHT_CENTER, count, FontId::new(14.0, theme::bold()), p.accent);
                let _ = count_w;
                text_in(ui, Rect::from_min_max(pos2(inner.left(), inner.bottom() - 34.0), pos2(inner.right(), inner.bottom() - 18.0)), what, 11.0, p.dim);
                font_in(ui, Rect::from_min_max(pos2(inner.left(), inner.bottom() - 17.0), inner.max), thing, FontId::new(13.5, theme::bold()), p.text);
            }
        }
        // How it began and ended: one small strip, not the headline.
        if let Some((first, last)) = strip {
            ui.add_space(10.0);
            let (row, _) = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover());
            ui.painter().rect_filled(row, 12.0, p.hover.gamma_multiply(0.35));
            let halves: Vec<(&str, &party_log::Play)> = if s.plays.len() == 1 { vec![("The only song", first)] } else { vec![("Opened with", first), ("Closed with", last)] };
            let hw = row.width() / halves.len() as f32;
            for (i, (what, play)) in halves.iter().enumerate() {
                let half = Rect::from_min_size(row.min + vec2(i as f32 * hw, 0.0), vec2(hw, row.height())).shrink2(vec2(10.0, 8.0));
                if i > 0 {
                    ui.painter().vline(half.left() - 10.0, half.y_range(), Stroke::new(1.0, p.border));
                }
                let art = Rect::from_min_size(half.min, vec2(half.height(), half.height()));
                cover(ui, art, art_of(play).as_deref(), 5.0, &play.track.name, Kind::Album);
                let words = Rect::from_min_max(pos2(art.right() + 9.0, half.top()), half.max);
                text_in(ui, words.with_max_y(words.center().y), what, 11.0, p.dim);
                font_in(ui, words.with_min_y(words.center().y), &play.track.name, FontId::new(12.5, theme::bold()), p.text);
            }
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
    let arts: Vec<Option<String>> = r.stretch.plays.iter().filter(|p| p.mix.is_some()).map(art_of).take(4).collect();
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
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if saved { "See its recap" } else { "See its recap: its mix isn't saved yet" });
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

#[cfg(test)]
#[test]
fn the_cards_picture_is_laid_out_whole_and_nothing_of_it_is_drawn() {
    // A window shorter than the card: its picture is still all of it, at full size,
    // and the frame it is made in draws nothing more than it would have.
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let r = party_log::demo(&[], "rich", 1_700_000_000_000);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 300.0));
    for frame in 0..3 {
        let input = egui::RawInput { screen_rect: Some(screen), time: Some(frame as f64 * 0.1), ..Default::default() };
        let mut job = None;
        let mut out = ctx.run_ui(input, |ui| {
            ui.label("the window");
            job = Some(card_job(ui.ctx(), &r, 520.0));
        });
        out.textures_delta.clear();
        let job = job.unwrap();
        let ppp = out.pixels_per_point;
        assert_eq!(job.size[0], (520.0 * ppp).round() as u32);
        assert!(job.size[1] as f32 > 2.0 * screen.height() * ppp, "the card {:?} isn't whole", job.size);
        assert!(!job.primitives.is_empty());
        let drawn: Vec<Rect> = out.shapes.iter().map(|s| s.shape.visual_bounding_rect()).collect();
        assert!(drawn.iter().all(|b| b.width() < 200.0 && b.height() < 40.0), "something of the card reached the window: {drawn:?}");
    }
}
