//! Liquid Horizon: the song as silk on its way to the horizon. Ribbons lie one behind the
//! other, the nearest as high as each note sounds now, bass in the middle and treble out to
//! either side (the left one is the left channel's); and what they were runs back through
//! them. A kick lifts the whole of it into one broad wave that can be seen rolling away
//! until it is gone.
//!
//! What drives what: the bands the heights; a kick, as heavy as the bass, the broad wave;
//! a heavy bottom how bright the crests are;
//! what strikes the light along the crests, which
//! travels with its swell; the sound's fullness the light on the horizon; how bright it
//! sounds how white the silk shines; silence a slow swell that breathes.
//!
//! It is drawn by the graphics card (`horizon.glsl`), with nothing but a small picture of
//! the last seconds' heights sent to it. Where that can't be had (no card, one that is only
//! imitated by the processor, a shader that won't build, a lost context), `ready` never
//! says so or `failed` does, and Harmonic Phase is shown in its place (see `flow`).

use crate::Locked;
use crate::ear::{BANDS, Heard, follow, soft};
use crate::flow::Tint;
use eframe::egui::{self, Painter, Rect, Shape};
use eframe::egui_glow::{self, CallbackFn};
use eframe::glow::{self, HasContext};
use std::sync::{Arc, Mutex};

/// The heights kept: so many across, and so many moments of them (`ROWS` in the shader).
const ACROSS: usize = 96;
const ROWS: usize = 160;
/// How long a swell takes to the horizon (seconds), and how far apart the history rows are.
const TRAVEL: f64 = 2.4;
const ROW_EVERY: f64 = TRAVEL / (ROWS - 3) as f64;
/// Up to `RIBBONS` silk ribbons plus one for the horizon light; and `STEPS` (see the shader).
const RIBBONS: i32 = 40;
const STEPS: i32 = 160;
/// Camera elevation angle in degrees (full-window Theater / background baseline).
#[cfg(test)]
const PITCH_DEG: f32 = 30.0;
/// Elevated oblique camera angle in wide Now Playing / Video Mode containers.
#[cfg(test)]
const WIDE_PITCH_DEG: f32 = 35.0;
/// Gentle compact camera angle for tiny mini strips (ramping across 54..82 pt, e.g. 62 pt Settings preview).
#[cfg(test)]
const MINI_PITCH_DEG: f32 = 24.0;
/// How often the card is asked whether all is well, in drawings.
const ASK_EVERY: u32 = 90;

/// How many ribbons to draw for a viewport size: full 40-ribbon density on full windows
/// (including 32:9 ultrawide Theater, gated out above 320 pt height), breathable spacing in
/// wide Now Playing / Video Mode strips (<= 230 pt), and 12+ ribbons on compact mini strips.
fn ribbons_for(width_px: i32, height_px: i32, scale: f32) -> i32 {
    let s = scale.max(0.5);
    let h_pt = (height_px.max(1) as f32) / s;
    let w_pt = (width_px.max(1) as f32) / s;
    let aspect = w_pt / h_pt.max(1.0);
    let full = (h_pt / 5.5).round();
    let wide = soft(2.4, 4.8, aspect) * (1.0 - soft(240.0, 320.0, h_pt));
    let spaced = (h_pt / 7.2).round();
    let target = (full + (spaced - full) * wide).round() as i32;
    target.clamp(12, RIBBONS)
}

/// Camera projection summary matching `horizon.glsl`'s vertex framing (for regression tests).
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
struct Camera {
    wide_strip: f32,
    mini: f32,
    pitch_deg: f32,
    fy: f32,
    near_y: f32,
    far_y: f32,
    wave_world: f32,
    ribbons: i32,
    /// Normalized vertical distance from top edge (`0.0`) to the tallest possible far crest (`h = 0.78`).
    far_headroom: f32,
    /// Average ground-plane spacing between adjacent ribbons in points.
    avg_gap_pt: f32,
}

#[cfg(test)]
fn camera_for(width_px: i32, height_px: i32, scale: f32) -> Camera {
    let s = scale.max(0.5);
    let w_px = width_px.max(1) as f32;
    let h_px = height_px.max(1) as f32;
    let h_pt = h_px / s;
    let aspect = w_px / h_px;
    let wide_strip = soft(2.6, 5.8, aspect) * (1.0 - soft(240.0, 320.0, h_pt));
    let compact_w = wide_strip * (1.0 - soft(88.0, 148.0, h_pt));
    let aspect_relief = soft(7.2, 11.2, aspect) * wide_strip;
    let mini = (1.0 - soft(54.0, 82.0, h_pt)) * wide_strip;
    let mut pitch_deg = PITCH_DEG + (WIDE_PITCH_DEG - PITCH_DEG) * wide_strip;
    pitch_deg += (MINI_PITCH_DEG - pitch_deg) * mini;
    let pitch = pitch_deg.to_radians();
    let (cp, sp) = (pitch.cos(), pitch.sin());
    const D: f32 = 2.65;
    let r = 3.25 + (3.65 - 3.25) * wide_strip;
    let z_mid = D * 0.45;
    let cam_y = r * sp;
    let cam_z = z_mid - r * cp;
    let mut fy = 1.1778 + (1.48 - 1.1778) * wide_strip;
    fy += (1.42 - fy) * mini;
    let cy0 = -cam_y * cp - cam_z * sp;
    let cz0 = cam_y * sp - cam_z * cp;
    let s0 = cy0 / cz0;
    let cy1 = -cam_y * cp + (D - cam_z) * sp;
    let cz1 = cam_y * sp + (D - cam_z) * cp;
    let mut near_y = 0.90 + (0.915 - 0.90) * wide_strip;
    near_y += (0.905 - near_y) * mini;
    let far_y = near_y - fy * (cy1 / cz1 - s0);
    let mut wave_world = 0.48 + (0.88 - 0.48) * wide_strip + (0.18 * compact_w + 0.08 * aspect_relief) * (1.0 - mini);
    wave_world += (0.72 - wave_world) * mini;
    let ribbons = ribbons_for(width_px, height_px, scale);
    let far_tall_norm = (fy * wave_world * cp / cz1).min((w_px / h_px) * 0.28 * (cz0 / cz1));
    let far_headroom = far_y - 0.78 * far_tall_norm;
    let avg_gap_pt = (near_y - far_y) * h_pt / ribbons as f32;
    Camera { wide_strip, mini, pitch_deg, fy, near_y, far_y, wave_world, ribbons, far_headroom, avg_gap_pt }
}

type Row = [[f32; 4]; ACROSS];

/// One drawing of it in a frame: how strong, and in what colours.
#[derive(Clone)]
struct Look {
    strength: f32,
    tint: Tint,
}

/// What the window's side leaves for the card's side.
struct Shared {
    rows: Box<[Row; ROWS]>,
    /// The newest row; how many there have been; how far on to the next (0 to 1).
    head: usize,
    written: u64,
    on: f32,
    time: f32,
    sound: [f32; 4],
    alive: f32,
    looks: [Look; 4],
    /// The card's side.
    card: Card,
    sent: u64,
    texture: Option<glow::Texture>,
}

/// How far the card is with it.
enum Card {
    Asked,
    Building { program: glow::Program, shaders: [glow::Shader; 2], waited: u32 },
    Ready { program: glow::Program, vao: glow::VertexArray, at: Places, drawn: u32 },
    Failed,
}

/// Where the shader's values go.
struct Places {
    past: Option<glow::UniformLocation>,
    rows: Option<glow::UniformLocation>,
    size: Option<glow::UniformLocation>,
    scale: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    sound: Option<glow::UniformLocation>,
    alive: Option<glow::UniformLocation>,
    light: Option<glow::UniformLocation>,
    strength: Option<glow::UniformLocation>,
    colors: Option<glow::UniformLocation>,
    glint: Option<glow::UniformLocation>,
    ribbons: Option<glow::UniformLocation>,
}

#[derive(Clone)]
pub struct Horizon {
    shared: Arc<Mutex<Shared>>,
    /// One for each time it is drawn in a frame, made once; and the one that only builds.
    calls: [Arc<CallbackFn>; 4],
    build: Arc<CallbackFn>,
    heard: Heard,
    lit: f32,
    /// The kick's wave, eased.
    lift: f32,
    /// How much of a beat there is lately.
    beat: f32,
    row_at: f64,
    drawn: usize,
}

impl Default for Horizon {
    fn default() -> Self {
        let look = Look { strength: 0.0, tint: Tint::NONE };
        let shared = Arc::new(Mutex::new(Shared {
            rows: Box::new([[[0.0; 4]; ACROSS]; ROWS]),
            head: 0,
            written: ROWS as u64,
            on: 0.0,
            time: 0.0,
            sound: [0.0; 4],
            alive: 0.0,
            looks: std::array::from_fn(|_| look.clone()),
            card: Card::Asked,
            sent: 0,
            texture: None,
        }));
        let call = |n: usize| {
            let shared = shared.clone();
            Arc::new(CallbackFn::new(move |info, painter| shared.locked().paint(painter.gl(), &info, n)))
        };
        let building = shared.clone();
        let build = Arc::new(CallbackFn::new(move |_, painter: &egui_glow::Painter| building.locked().build(painter.gl())));
        Self { calls: std::array::from_fn(call), build, shared, heard: Heard::SILENCE, lit: 0.0, lift: 0.0, beat: 0.0, row_at: 0.0, drawn: 0 }
    }
}

/// What both sides make of band `at`, where they meet in the middle: `apart` of the way
/// from one picture of both (0) to `right`'s or the left's own (1).
fn sided(heard: &Heard, right: bool, at: f32, apart: f32) -> f32 {
    let (own, other) = (heard.band(right, at), heard.band(!right, at));
    own + (other - own) * 0.5 * (1.0 - apart)
}

impl Horizon {
    /// Whether the card can draw it; and whether it has shown that it can't.
    pub fn ready(&self) -> bool {
        matches!(self.shared.locked().card, Card::Ready { .. })
    }
    pub fn failed(&self) -> bool {
        matches!(self.shared.locked().card, Card::Failed)
    }

    /// Has the card get ready, a little each frame, where nothing is seen of it.
    pub fn prepare(&self, painter: &Painter) {
        let rect = Rect::from_min_size(painter.clip_rect().min, egui::vec2(1.0, 1.0));
        painter.add(Shape::Callback(egui::PaintCallback { rect, callback: self.build.clone() }));
        painter.ctx().request_repaint();
    }

    /// Ends waiting for the card once the fallback takes over, unless it became ready meanwhile.
    pub fn give_up(&self) {
        let mut shared = self.shared.locked();
        if !matches!(shared.card, Card::Ready { .. }) {
            shared.card = Card::Failed;
        }
    }

    /// Loses the card, as a driver starting over would (for a test run).
    #[cfg(feature = "dev")]
    pub fn lose(&self) {
        self.shared.locked().card = Card::Failed;
    }

    /// On to `now` (seconds, `dt` since the last), with what is heard.
    pub fn step(&mut self, now: f64, dt: f32, heard: &Heard, still: bool) {
        let h = &mut self.heard;
        if still {
            // Motion turned down: only the song's slow shape, and no light that strikes.
            for (at, to) in h.left.iter_mut().chain(&mut h.right).zip(heard.left.iter().chain(&heard.right)) {
                follow(at, *to * 0.7, dt, 1.1, 1.6);
            }
            follow(&mut h.body, heard.body, dt, 1.1, 1.6);
            follow(&mut h.alive, heard.alive, dt, 1.1, 1.6);
            follow(&mut h.heavy, heard.heavy, dt, 1.1, 1.6);
            (h.hit, h.low_hit, h.kick, h.bass, h.bright) = (0.0, 0.0, 0.0, h.body, 0.4);
        } else {
            *h = *heard;
        }
        follow(&mut self.lit, h.hit, dt, 0.02, 0.12);
        // (More than in proportion: what still rings of one kick leaves room for the next.)
        follow(&mut self.lift, h.kick.powf(1.4), dt, 0.03, 0.08);
        follow(&mut self.beat, h.kick, dt, 0.1, 1.4);
        let h = &self.heard;
        let shared = &mut *self.shared.locked();
        if now - self.row_at > 1.0 || now < self.row_at {
            self.row_at = now;
        }
        while now - self.row_at >= ROW_EVERY {
            // This moment is the past's from now on, and the next begins as it was.
            let was = shared.rows[shared.head];
            shared.head = (shared.head + 1) % ROWS;
            shared.rows[shared.head] = was;
            shared.written += 1;
            self.row_at += ROW_EVERY;
        }
        shared.on = ((now - self.row_at) / ROW_EVERY) as f32;
        let row = &mut shared.rows[shared.head];
        // The least there is in the middle: where the bass is out, the silk sags and isn't torn.
        let low = h.left[..8].iter().chain(&h.right[..8]).sum::<f32>() / 16.0;
        for (i, to) in row.iter_mut().enumerate() {
            let x = i as f32 / (ACROSS - 1) as f32 * 2.0 - 1.0;
            let out = x.abs();
            // (Both sides meet round in the middle, not in a point.)
            let place = out * out * 1.12 / (out + 0.12);
            let v = sided(h, x > 0.0, place * (BANDS - 3) as f32, soft(0.0, 0.2, out));
            let v = v + (0.9 * low - v).max(0.0) * (1.0 - soft(0.0, 0.4, out));
            // (The bass swells the most, the treble ripples.)
            // (Under a beat it lies lower, so each kick's wave stands out of it.)
            let own = 0.56 * v.powf(1.2) * (1.0 - 0.4 * out) * (1.0 - 0.5 * self.beat);
            // A kick lifts all of it, broad and round: the wave that rolls away.
            let wave = 0.8 * self.lift * (-3.0 * x * x).exp();
            *to = [own + (1.0 - own) * wave, self.lit * (0.35 + 0.65 * v), 0.0, 0.0];
        }
        // (Round and round after an hour: the shader counts in 32 bits.)
        shared.time = (now % 3600.0) as f32;
        shared.sound = [h.heavy, h.body, self.lit, h.bright];
        shared.alive = h.alive;
        self.drawn = 0;
    }

    pub fn settling(&self) -> bool {
        self.heard.alive > 0.01 || self.heard.body > 0.01
    }

    pub fn draw(&mut self, painter: &Painter, area: Rect, tint: &Tint) {
        if !(area.width() > 0.0 && area.height() > 0.0) {
            return;
        }
        let n = self.drawn.min(self.calls.len() - 1);
        self.drawn += 1;
        self.shared.locked().looks[n] = Look { strength: painter.opacity(), tint: *tint };
        painter.add(Shape::Callback(egui::PaintCallback { rect: area, callback: self.calls[n].clone() }));
    }
}

/// Whether `renderer` is the processor playing at being a graphics card.
fn imitated(renderer: &str) -> bool {
    let name = renderer.to_lowercase();
    ["llvmpipe", "softpipe", "swiftshader", "swrast", "software", "gdi generic", "basic render", "warp"].iter().any(|s| name.contains(s))
}

/// The shader's words: a developer build reads them from the file `--viz-shader` names.
fn words() -> String {
    #[cfg(feature = "dev")]
    if let Some(text) = crate::args::all().skip_while(|a| a != "--viz-shader").nth(1).and_then(|p| std::fs::read_to_string(p).ok()) {
        return text;
    }
    include_str!("horizon.glsl").to_owned()
}

impl Shared {
    /// One step nearer to being ready. The card builds the shaders while the app goes on:
    /// it is asked how it went only once it says it is done, or has had a while.
    fn build(&mut self, gl: &Arc<glow::Context>) {
        match &mut self.card {
            Card::Asked => {
                self.card = match unsafe { start(gl) } {
                    Ok((program, shaders)) => Card::Building { program, shaders, waited: 0 },
                    Err(e) => {
                        log::info!("Liquid Horizon isn't drawn here: {e}");
                        Card::Failed
                    }
                }
            }
            Card::Building { program, shaders, waited } => {
                *waited += 1;
                let says = gl.supported_extensions().contains("GL_KHR_parallel_shader_compile") || gl.supported_extensions().contains("GL_ARB_parallel_shader_compile");
                if if says { !unsafe { gl.get_program_completion_status(*program) } } else { *waited < 12 } {
                    return;
                }
                let (program, shaders) = (*program, *shaders);
                self.card = match unsafe { finish(gl, program, shaders) } {
                    Ok((vao, at)) => Card::Ready { program, vao, at, drawn: 0 },
                    Err(e) => {
                        log::warn!("Liquid Horizon's shader: {e}");
                        Card::Failed
                    }
                };
            }
            _ => {}
        }
    }

    fn paint(&mut self, gl: &Arc<glow::Context>, info: &egui::PaintCallbackInfo, n: usize) {
        let Card::Ready { program, vao, at, drawn } = &mut self.card else { return };
        let look = &self.looks[n];
        let size = info.viewport_in_pixels();
        if size.width_px <= 0 || size.height_px <= 0 {
            return;
        }
        unsafe {
            gl.use_program(Some(*program));
            gl.bind_vertex_array(Some(*vao));
            gl.active_texture(glow::TEXTURE0);
            if self.texture.is_none() {
                self.texture = gl.create_texture().ok();
                gl.bind_texture(glow::TEXTURE_2D, self.texture);
                for (what, how) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, what, how as i32);
                }
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, ACROSS as i32, ROWS as i32, 0, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(None));
                self.sent = 0;
            }
            gl.bind_texture(glow::TEXTURE_2D, self.texture);
            // The rows written since the last drawing, and the one still being written.
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            for back in 0..=(self.written - self.sent).min(ROWS as u64 - 1) as usize {
                let row = (self.head + ROWS - back) % ROWS;
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, row as i32, ACROSS as i32, 1, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(Some(bytes(&self.rows[row]))));
            }
            self.sent = self.written;
            gl.uniform_1_i32(at.past.as_ref(), 0);
            gl.uniform_2_f32(at.rows.as_ref(), self.head as f32, self.on);
            gl.uniform_2_f32(at.size.as_ref(), size.width_px as f32, size.height_px as f32);
            gl.uniform_1_f32(at.scale.as_ref(), info.pixels_per_point);
            gl.uniform_1_f32(at.time.as_ref(), self.time);
            let [bass, body, hit, bright] = self.sound;
            gl.uniform_4_f32(at.sound.as_ref(), bass, body, hit, bright);
            gl.uniform_1_f32(at.alive.as_ref(), self.alive);
            gl.uniform_1_f32(at.light.as_ref(), look.tint.light());
            gl.uniform_1_f32(at.strength.as_ref(), look.strength);
            let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
            let mut colors = [0.0; 15];
            for (i, to) in colors.chunks_exact_mut(3).enumerate() {
                to.copy_from_slice(&rgb(look.tint.color(i as f32 / 4.0)));
            }
            gl.uniform_3_f32_slice(at.colors.as_ref(), &colors);
            let [r, g, b] = rgb(look.tint.glint());
            gl.uniform_3_f32(at.glint.as_ref(), r, g, b);
            let ribbons = ribbons_for(size.width_px, size.height_px, info.pixels_per_point);
            gl.uniform_1_f32(at.ribbons.as_ref(), ribbons as f32);
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 2 * (STEPS + 1), ribbons + 1);
            gl.bind_vertex_array(None);
            *drawn += 1;
            if *drawn % ASK_EVERY == 1 {
                let error = gl.get_error();
                if error != glow::NO_ERROR {
                    log::warn!("Liquid Horizon: the graphics card said {error:#x}; drawn flat from here on");
                    let (program, vao) = (*program, *vao);
                    gl.bind_texture(glow::TEXTURE_2D, None);
                    gl.use_program(None);
                    gl.delete_vertex_array(vao);
                    gl.delete_program(program);
                    if let Some(tex) = self.texture.take() {
                        gl.delete_texture(tex);
                    }
                    self.card = Card::Failed;
                }
            }
        }
    }
}

/// A row as the card reads it.
fn bytes(row: &Row) -> &[u8] {
    // SAFETY: a row is nothing but f32s in a line, any of which is four bytes.
    unsafe { std::slice::from_raw_parts(row.as_ptr().cast(), std::mem::size_of::<Row>()) }
}

/// Hands the card the shaders, not waiting for it to have built them.
unsafe fn start(gl: &glow::Context) -> Result<(glow::Program, [glow::Shader; 2]), String> {
    unsafe {
        let renderer = gl.get_parameter_string(glow::RENDERER);
        #[cfg(feature = "dev")]
        let renderer = if crate::args::all().any(|a| a == "--viz-no-card") { "llvmpipe (as asked)".to_owned() } else { renderer };
        // (A test run may have it drawn by an imitated one all the same, however slowly.)
        #[cfg(feature = "dev")]
        let renderer = if crate::args::all().any(|a| a == "--viz-any-card") { String::new() } else { renderer };
        if imitated(&renderer) {
            return Err(format!("{renderer} is no graphics card"));
        }
        let version = gl.version();
        let top = match (version.is_embedded, version.major, version.minor) {
            (true, 3.., _) => "#version 300 es\nprecision highp float;\nprecision highp int;\n",
            (false, 4.., _) | (false, 3, 3..) => "#version 330\n",
            _ => return Err(format!("OpenGL {}.{} is too old for it", version.major, version.minor)),
        };
        let text = words();
        let program = gl.create_program()?;
        let build = |kind, define: &str| -> Result<glow::Shader, String> {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{top}{define}{text}"));
            gl.compile_shader(shader);
            gl.attach_shader(program, shader);
            Ok(shader)
        };
        let vertex = match build(glow::VERTEX_SHADER, "#define VERTEX\n") {
            Ok(s) => s,
            Err(e) => {
                gl.delete_program(program);
                return Err(e);
            }
        };
        let fragment = match build(glow::FRAGMENT_SHADER, "") {
            Ok(s) => s,
            Err(e) => {
                gl.detach_shader(program, vertex);
                gl.delete_shader(vertex);
                gl.delete_program(program);
                return Err(e);
            }
        };
        let shaders = [vertex, fragment];
        gl.link_program(program);
        Ok((program, shaders))
    }
}

/// How the building went, and what drawing with it takes.
unsafe fn finish(gl: &glow::Context, program: glow::Program, shaders: [glow::Shader; 2]) -> Result<(glow::VertexArray, Places), String> {
    unsafe {
        let linked = gl.get_program_link_status(program);
        let said = if linked { String::new() } else { format!("{} {} {}", gl.get_shader_info_log(shaders[0]), gl.get_shader_info_log(shaders[1]), gl.get_program_info_log(program)) };
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !linked {
            gl.delete_program(program);
            return Err(said);
        }
        let at = |name| gl.get_uniform_location(program, name);
        let places = Places {
            past: at("u_past"),
            rows: at("u_rows"),
            size: at("u_size"),
            scale: at("u_scale"),
            time: at("u_time"),
            sound: at("u_sound"),
            alive: at("u_alive"),
            light: at("u_light"),
            strength: at("u_strength"),
            colors: at("u_colors"),
            glint: at("u_glint"),
            ribbons: at("u_ribbons"),
        };
        let vao = match gl.create_vertex_array() {
            Ok(vao) => vao,
            Err(e) => {
                gl.delete_program(program);
                return Err(e);
            }
        };
        Ok((vao, places))
    }
}

#[cfg(test)]
#[path = "horizon_tests.rs"]
mod tests;
