//! Emoji in a line of words, in colour: a small set of Twemoji's pictures (CC-BY 4.0, see
//! LICENSES.txt), as egui's fonts have none in colour and a system's own may not have them
//! at all. Only what is compiled in here is ever drawn: nothing is fetched for one.
//!
//! In a line each is kept room for as a letter nobody sees, and its picture drawn there
//! once the line is laid out (see `Line`). One with no picture here stays as the fonts
//! have it.

use crate::theme;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, Color32, Context, FontId, Galley, Pos2, Rect, TextureHandle, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use unicode_segmentation::UnicodeSegmentation as _;

const PICTURES: [(char, &[u8]); 60] = [
    ('\u{1f319}', include_bytes!("../assets/twemoji/1f319.png")),
    ('\u{1f37b}', include_bytes!("../assets/twemoji/1f37b.png")),
    ('\u{1f389}', include_bytes!("../assets/twemoji/1f389.png")),
    ('\u{1f3a4}', include_bytes!("../assets/twemoji/1f3a4.png")),
    ('\u{1f3a7}', include_bytes!("../assets/twemoji/1f3a7.png")),
    ('\u{1f3b5}', include_bytes!("../assets/twemoji/1f3b5.png")),
    ('\u{1f3b6}', include_bytes!("../assets/twemoji/1f3b6.png")),
    ('\u{1f3b8}', include_bytes!("../assets/twemoji/1f3b8.png")),
    ('\u{1f3b9}', include_bytes!("../assets/twemoji/1f3b9.png")),
    ('\u{1f440}', include_bytes!("../assets/twemoji/1f440.png")),
    ('\u{1f44b}', include_bytes!("../assets/twemoji/1f44b.png")),
    ('\u{1f44d}', include_bytes!("../assets/twemoji/1f44d.png")),
    ('\u{1f44e}', include_bytes!("../assets/twemoji/1f44e.png")),
    ('\u{1f44f}', include_bytes!("../assets/twemoji/1f44f.png")),
    ('\u{1f451}', include_bytes!("../assets/twemoji/1f451.png")),
    ('\u{1f480}', include_bytes!("../assets/twemoji/1f480.png")),
    ('\u{1f483}', include_bytes!("../assets/twemoji/1f483.png")),
    ('\u{1f496}', include_bytes!("../assets/twemoji/1f496.png")),
    ('\u{1f499}', include_bytes!("../assets/twemoji/1f499.png")),
    ('\u{1f49a}', include_bytes!("../assets/twemoji/1f49a.png")),
    ('\u{1f49c}', include_bytes!("../assets/twemoji/1f49c.png")),
    ('\u{1f4a5}', include_bytes!("../assets/twemoji/1f4a5.png")),
    ('\u{1f4af}', include_bytes!("../assets/twemoji/1f4af.png")),
    ('\u{1f525}', include_bytes!("../assets/twemoji/1f525.png")),
    ('\u{1f57a}', include_bytes!("../assets/twemoji/1f57a.png")),
    ('\u{1f5a4}', include_bytes!("../assets/twemoji/1f5a4.png")),
    ('\u{1f600}', include_bytes!("../assets/twemoji/1f600.png")),
    ('\u{1f601}', include_bytes!("../assets/twemoji/1f601.png")),
    ('\u{1f602}', include_bytes!("../assets/twemoji/1f602.png")),
    ('\u{1f604}', include_bytes!("../assets/twemoji/1f604.png")),
    ('\u{1f605}', include_bytes!("../assets/twemoji/1f605.png")),
    ('\u{1f609}', include_bytes!("../assets/twemoji/1f609.png")),
    ('\u{1f60a}', include_bytes!("../assets/twemoji/1f60a.png")),
    ('\u{1f60d}', include_bytes!("../assets/twemoji/1f60d.png")),
    ('\u{1f60e}', include_bytes!("../assets/twemoji/1f60e.png")),
    ('\u{1f60f}', include_bytes!("../assets/twemoji/1f60f.png")),
    ('\u{1f618}', include_bytes!("../assets/twemoji/1f618.png")),
    ('\u{1f621}', include_bytes!("../assets/twemoji/1f621.png")),
    ('\u{1f622}', include_bytes!("../assets/twemoji/1f622.png")),
    ('\u{1f62c}', include_bytes!("../assets/twemoji/1f62c.png")),
    ('\u{1f62d}', include_bytes!("../assets/twemoji/1f62d.png")),
    ('\u{1f62e}', include_bytes!("../assets/twemoji/1f62e.png")),
    ('\u{1f634}', include_bytes!("../assets/twemoji/1f634.png")),
    ('\u{1f642}', include_bytes!("../assets/twemoji/1f642.png")),
    ('\u{1f643}', include_bytes!("../assets/twemoji/1f643.png")),
    ('\u{1f64c}', include_bytes!("../assets/twemoji/1f64c.png")),
    ('\u{1f64f}', include_bytes!("../assets/twemoji/1f64f.png")),
    ('\u{1f680}', include_bytes!("../assets/twemoji/1f680.png")),
    ('\u{1f914}', include_bytes!("../assets/twemoji/1f914.png")),
    ('\u{1f923}', include_bytes!("../assets/twemoji/1f923.png")),
    ('\u{1f929}', include_bytes!("../assets/twemoji/1f929.png")),
    ('\u{1f92f}', include_bytes!("../assets/twemoji/1f92f.png")),
    ('\u{1f970}', include_bytes!("../assets/twemoji/1f970.png")),
    ('\u{1f973}', include_bytes!("../assets/twemoji/1f973.png")),
    ('\u{1f97a}', include_bytes!("../assets/twemoji/1f97a.png")),
    ('\u{1faa9}', include_bytes!("../assets/twemoji/1faa9.png")),
    ('\u{2705}', include_bytes!("../assets/twemoji/2705.png")),
    ('\u{2728}', include_bytes!("../assets/twemoji/2728.png")),
    ('\u{2764}', include_bytes!("../assets/twemoji/2764.png")),
    ('\u{2b50}', include_bytes!("../assets/twemoji/2b50.png")),
];

/// The letter kept room with: one a line may be broken before and after, as an emoji's is.
const ROOM: char = '\u{4e00}';

/// Which picture `cluster` (one letter as it is read, marks and all) is drawn as. One in a
/// skin's colour is drawn in the usual one's.
fn picture_of(cluster: &str) -> Option<usize> {
    let mut chars = cluster.chars().filter(|c| !matches!(c, '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}'));
    let first = chars.next()?;
    if chars.next().is_some() || cluster.contains('\u{fe0e}') {
        return None;
    }
    PICTURES.iter().position(|(c, _)| *c == first)
}

fn texture(ctx: &Context, i: usize) -> TextureHandle {
    static LOADED: Mutex<Option<HashMap<usize, TextureHandle>>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap();
    loaded.get_or_insert_default().entry(i).or_insert_with(|| {
        // (With smaller copies of it to draw from: at a quarter of its size it is jagged.)
        let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let img = PICTURES.get(i).and_then(|(_, png)| crate::decode::cover(png).ok()).map_or_else(|| image::RgbaImage::new(1, 1), |i| i.to_rgba8());
        let size = [img.width() as usize, img.height() as usize];
        ctx.load_texture(format!("emoji-{i}"), egui::ColorImage::from_rgba_unmultiplied(size, &img), options)
    }).clone()
}

/// Draws the emoji `c` in `rect`, `alpha` of it (nothing for one not here).
pub fn paint(ctx: &Context, painter: &egui::Painter, c: char, rect: Rect, alpha: f32) {
    if let Some(i) = PICTURES.iter().position(|(p, _)| *p == c) {
        painter.image(texture(ctx, i).id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
    }
}

/// Words laid out with their emoji: where each is, by the letter kept for it.
#[derive(Clone)]
pub struct Line {
    pub galley: Arc<Galley>,
    emoji: Vec<(usize, usize)>,
    side: f32,
}

/// The parts of a line: words in a font and a colour each.
pub type Part<'a> = (&'a str, FontId, Color32);

impl Line {
    /// `parts` one after another, within `wide` and on `rows` rows at most (the last ending
    /// in "\u{2026}" where there is more).
    pub fn new(ctx: &Context, parts: &[Part], wide: f32, rows: usize) -> Line {
        let mut job = LayoutJob { wrap: TextWrapping { max_width: wide, max_rows: rows, break_anywhere: false, overflow_character: Some('\u{2026}') }, ..Default::default() };
        let (mut emoji, mut at, mut side) = (Vec::new(), 0, 0.0f32);
        for (words, font, color) in parts {
            let own = (font.size * 1.28).round();
            side = side.max(own);
            // (The letter as large as makes it just as wide, in a line no higher for it.)
            // (Its width as laid out: where no font has it, a box stands in, as wide as it is.)
            let (wide, high) = ctx.fonts_mut(|f| (f.layout_no_wrap(ROOM.into(), font.clone(), Color32::TRANSPARENT).size().x, f.row_height(font)));
            let letter = FontId::new(font.size * (own + 1.0) / wide.max(1.0), font.family.clone());
            let kept = TextFormat { line_height: Some(high), ..TextFormat::simple(letter, Color32::TRANSPARENT) };
            let plain = TextFormat::simple(font.clone(), *color);
            let mut run = String::new();
            let push = |job: &mut LayoutJob, at: &mut usize, run: &mut String| {
                if !run.is_empty() {
                    let shown = theme::drawable(ctx, run, font).into_owned();
                    // (Taken off its ends with an emoji no font has: a space between words is kept.)
                    let shown = if shown.len() == run.len() { shown } else { format!("{}{}{}", if run.starts_with(' ') { " " } else { "" }, shown.trim(), if run.ends_with(' ') { " " } else { "" }) };
                    *at += shown.chars().count();
                    job.append(&shown, 0.0, plain.clone());
                    run.clear();
                }
            };
            for cluster in words.graphemes(true) {
                if let Some(i) = picture_of(cluster) {
                    push(&mut job, &mut at, &mut run);
                    emoji.push((at, i));
                    job.append(ROOM.encode_utf8(&mut [0; 4]), 0.0, kept.clone());
                    at += 1;
                } else {
                    run.push_str(cluster);
                }
            }
            push(&mut job, &mut at, &mut run);
        }
        Line { galley: ctx.fonts_mut(|f| f.layout_job(job)), emoji, side }
    }

    pub fn size(&self) -> egui::Vec2 {
        self.galley.size()
    }

    /// Where its emoji are, from its own corner.
    fn spots(&self) -> Vec<(Rect, usize)> {
        let mut spots = Vec::new();
        let (mut from, mut next) = (0, self.emoji.iter().peekable());
        for row in &self.galley.rows {
            while let Some((at, picture)) = next.next_if(|(at, _)| *at < from + row.row.glyphs.len()) {
                let Some(g) = row.row.glyphs.get(at - from).filter(|g| g.chr == ROOM) else { continue };
                let side = self.side.min(row.row.size.y);
                spots.push((Rect::from_min_size(pos2(row.pos.x + g.pos.x, row.pos.y + (row.row.size.y - side) / 2.0), vec2(side, side)), *picture));
            }
            from += row.row.glyphs.len();
        }
        spots
    }

    /// Draws it with its corner at `at`, `alpha` of it.
    pub fn paint(&self, ctx: &Context, painter: &egui::Painter, at: Pos2, alpha: f32) {
        painter.add(egui::epaint::TextShape::new(at, self.galley.clone(), Color32::PLACEHOLDER).with_opacity_factor(alpha));
        for (spot, picture) in self.spots() {
            painter.image(texture(ctx, picture).id(), spot.translate(at.to_vec2()), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
        }
    }
}

/// Whether `words` are emoji alone, three at most: said as large as that deserves.
pub fn only_a_few(words: &str) -> bool {
    let mut n = 0;
    words.graphemes(true).filter(|g| *g != " ").all(|g| {
        n += 1;
        picture_of(g).is_some()
    }) && (1..=3).contains(&n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_fonts<T>(does: impl FnOnce(&Context) -> T) -> T {
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        let mut does = Some(does);
        let mut got = None;
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(does) = does.take() {
                got = Some(does(ui.ctx()));
            }
        }).textures_delta.clear();
        got.unwrap()
    }

    #[test]
    fn every_picture_is_one() {
        for (c, png) in PICTURES {
            let img = crate::decode::cover(png).unwrap();
            assert_eq!((img.width(), img.height()), (72, 72), "{c}");
        }
        assert_eq!(picture_of("\u{2764}\u{fe0f}"), picture_of("\u{2764}"));
        assert_eq!(picture_of("\u{1f44d}\u{1f3fd}"), picture_of("\u{1f44d}"));
        assert!(picture_of("\u{1f44d}").is_some());
        assert_eq!(picture_of("\u{2764}\u{200d}\u{1f525}"), None, "a heart on fire is no heart");
        assert_eq!((picture_of("a"), picture_of("")), (None, None));
    }

    /// Each picture is where its letter was kept room for, on whatever row, in and out of
    /// words, and nothing is drawn for one cut off the end.
    #[test]
    fn an_emoji_is_drawn_where_it_was_said() {
        with_fonts(|ctx| {
            let font = FontId::new(13.0, egui::FontFamily::Proportional);
            let line = |words: &str, wide: f32, rows: usize| Line::new(ctx, &[(words, font.clone(), Color32::WHITE)], wide, rows);
            let one = line("ab \u{1f389} cd", 400.0, 1);
            let spots = one.spots();
            assert_eq!(spots.len(), 1);
            let ab = line("ab ", 400.0, 1).size().x;
            assert!((spots[0].0.left() - ab).abs() < 1.5, "{spots:?} after {ab}");
            assert!((one.size().x - line("ab  cd", 400.0, 1).size().x - spots[0].0.width() - 1.0).abs() < 1.5, "as much room as it takes");
            let many = line(&"\u{1f389}".repeat(40), 200.0, 9);
            assert_eq!(many.spots().len(), 40);
            assert!(many.spots().iter().all(|(r, _)| r.left() >= -0.5 && r.right() <= 201.0), "and they wrap");
            assert!(many.galley.rows.len() > 2);
            let cut = line(&"\u{1f389}".repeat(40), 200.0, 1);
            assert!(cut.galley.elided && cut.spots().len() < 14 && !cut.spots().is_empty());
            assert!(cut.spots().iter().all(|(r, _)| r.right() <= 201.0));
            // (Someone may well say the letter that keeps the room.)
            assert_eq!(line("\u{4e00}\u{1f389}\u{4e00}", 200.0, 1).spots().len(), 1);
        });
    }

    #[test]
    fn a_few_alone_are_large() {
        assert!(only_a_few("\u{1f389}") && only_a_few("\u{1f389} \u{1f525}\u{2764}\u{fe0f}"));
        assert!(!only_a_few("") && !only_a_few("a\u{1f389}") && !only_a_few(&"\u{1f389}".repeat(4)));
    }
}
