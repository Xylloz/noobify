use super::*;

#[test]
fn a_processor_playing_at_a_card_is_known() {
    for name in ["llvmpipe (LLVM 15.0.7, 256 bits)", "Google SwiftShader", "GDI Generic", "ANGLE (Microsoft, Microsoft Basic Render Driver Direct3D11)", "softpipe"] {
        assert!(imitated(name), "{name}");
    }
    for name in ["NVIDIA GeForce RTX 5070/PCIe/SSE2", "AMD Radeon RX 6600", "Intel(R) UHD Graphics 630", "Apple M2", "Mesa Intel(R) Iris(R) Xe Graphics"] {
        assert!(!imitated(name), "{name}");
    }
}

/// The past lies behind the present evenly, whatever the frame rate: what was heard is at
/// the same place after the same time.
#[test]
fn a_swell_rolls_away_by_the_clock() {
    let after = |fps: f64| {
        let mut h = Horizon::default();
        for n in 0..=(1.2 * fps) as usize {
            let now = 10.0 + n as f64 / fps;
            let loud = if now < 10.2 { 1.0 } else { 0.0 };
            h.step(now, 1.0 / fps as f32, &Heard { left: [loud; BANDS], right: [loud; BANDS], alive: 1.0, ..Heard::SILENCE }, false);
        }
        let s = h.shared.locked();
        // How far back the end of it is, in rows.
        (0..ROWS).find(|back| s.rows[(s.head + ROWS - back) % ROWS][ACROSS / 2][0] > 0.3).unwrap() as f64 + s.on as f64
    };
    let (slow, usual, fast) = (after(30.0), after(60.0), after(144.0));
    let due = 1.0 / ROW_EVERY;
    for rows in [slow, usual, fast] {
        assert!((rows - due).abs() < 2.5, "{rows} rows back, {due} due");
    }
}

/// The left channel is on the left, the right on the right, and they meet in the middle.
#[test]
fn each_side_is_on_its_own_side() {
    let mut h = Horizon::default();
    h.step(1.0, 0.016, &Heard { left: [0.9; BANDS], right: [0.1; BANDS], alive: 1.0, ..Heard::SILENCE }, false);
    let s = h.shared.locked();
    let row = &s.rows[s.head];
    assert!(row[10][0] > 3.0 * row[ACROSS - 11][0]);
    let steepest = row.windows(2).map(|w| (w[0][0] - w[1][0]).abs()).fold(0.0, f32::max);
    assert!(steepest < 0.12, "torn in the middle: {steepest}");
}

/// A kick lifts all of it, not only where its own notes are; and what is there stays within
/// the picture's height.
#[test]
fn a_kick_is_one_broad_wave() {
    let risen = |kick: f32, loud: f32| {
        let mut h = Horizon::default();
        for n in 0..6 {
            h.step(1.0 + n as f64 / 60.0, 1.0 / 60.0, &Heard { left: [loud; BANDS], right: [loud; BANDS], kick, bass: 1.0, alive: 1.0, ..Heard::SILENCE }, false);
        }
        let s = h.shared.locked();
        s.rows[s.head]
    };
    let (without, with) = (risen(0.0, 0.1), risen(1.0, 0.1));
    assert!(with[ACROSS / 2][0] > without[ACROSS / 2][0] + 0.4);
    assert!(with[ACROSS / 4][0] > without[ACROSS / 4][0] + 0.15);
    assert!(risen(1.0, 1.0).iter().all(|c| c[0] <= 1.0));
}

/// The shader counts what this side counts.
#[test]
fn the_shader_s_numbers_are_ours() {
    let text = include_str!("horizon.glsl");
    for line in [
        format!("const int RIBBONS = {RIBBONS};"),
        format!("const int STEPS = {STEPS};"),
        format!("const float ROWS = {ROWS}.0;"),
        format!("const float PITCH_DEG = {PITCH_DEG}.0;"),
        format!("const float WIDE_PITCH_DEG = {WIDE_PITCH_DEG}.0;"),
        format!("const float MINI_PITCH_DEG = {MINI_PITCH_DEG}.0;"),
    ] {
        assert!(text.contains(&line), "{line}");
    }
}

/// Every uniform declared in `horizon.glsl` has a matching lookup in `horizon.rs`
/// (and vice versa), catching renamed or dropped shader uniforms at test time.
#[test]
fn every_shader_uniform_is_bound_in_rust() {
    let glsl = include_str!("horizon.glsl");
    let rs = include_str!("horizon.rs");
    let mut glsl_uniforms = Vec::new();
    for line in glsl.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("uniform ") {
            let name = rest.split_whitespace().nth(1).unwrap().trim_end_matches(';').split('[').next().unwrap();
            glsl_uniforms.push(name);
            let needle = format!("at(\"{name}\")");
            assert!(rs.contains(&needle), "horizon.rs missing uniform lookup {needle}");
        }
    }
    assert!(glsl_uniforms.len() >= 12, "parsed too few uniforms: {glsl_uniforms:?}");
    // Also check no stale `at("u_...")` lookup in horizon.rs is absent from horizon.glsl.
    for part in rs.split("at(\"u_").skip(1) {
        if let Some(end) = part.find('"') {
            let name = format!("u_{}", &part[..end]);
            assert!(glsl_uniforms.contains(&name.as_str()), "horizon.rs looks up undeclared uniform {name}");
        }
    }
}

/// Shipped `horizon.glsl` enforces original Theater parity (including 32:9 ultrawide),
/// wide-strip oblique relief, smooth far-horizon phase wrap, and analytical foreground-silhouette
/// occlusion without opaque ground paint.
#[test]
fn shipped_shader_preserves_theater_and_video_mode_contracts() {
    let glsl = include_str!("horizon.glsl");
    // P2-1: Theater Mode reach keeps original +3.0 * u_scale (no unconditional +4.0).
    assert!(glsl.contains("+ mix(3.0, 3.2, wide_strip) * u_scale"), "Theater reach must mix from 3.0");
    assert!(!glsl.contains("+ 4.0 * u_scale"), "unconditional +4.0 alters Theater Mode");
    // P2-2: wide_strip gates on both aspect and height so 32:9 ultrawide Theater stays 0.0.
    assert!(glsl.contains("smoothstep(2.6, 5.8, aspect) * (1.0 - smoothstep(240.0, 320.0, h_pt))"), "missing height gate on wide_strip");
    // M1: old 75..160 pt pitch collapse to 12 deg is gone.
    assert!(!glsl.contains("smoothstep(75.0, 160.0"), "old 75..160 pt strip collapse must not return");
    assert!(!glsl.contains("radians(12.0)"), "old 12 deg flat pitch must not return");
    // M5: Theater keeps FY=1.1778 and original compositing path.
    assert!(glsl.contains("float fy = mix(1.1778, 1.48, wide_strip);"), "Theater FY must stay 1.1778");
    assert!(glsl.contains("if (v_wide <= 0.001)"), "missing original Theater compositing guard");
    // M3: Wide-strip relief shaping and amplitude boost are present in shipped GLSL.
    assert!(glsl.contains("float shaped = w_raw / (0.66 + 0.44 * w_raw);"), "missing wide-strip peak shaping");
    assert!(glsl.contains("float wave_world = mix(0.48, 0.88, wide_strip)"), "missing wide-strip wave_world relief");
    // P2-3 & M4: Analytical foreground-silhouette occlusion (zero opaque u_ground paint).
    assert!(!glsl.contains("u_ground"), "opaque u_ground paint degrades Clear glass and picture backdrops");
    assert!(glsl.contains("v_occlude = vec3(front_solid, front_pre, front_spawn);"), "missing vertex silhouette occlusion");
    assert!(glsl.contains("a *= mix(1.0, vis, v_wide);"), "missing fragment silhouette occlusion");
    // P2-5: Wide-strip fog fades to 0 at f == 0 so the farthest ribbon wraps without a 1-frame pop.
    assert!(glsl.contains("float fog_wide = (0.58 + 0.42 * f) * sqrt(0.42 + 0.58 * f) * smoothstep(0.0, fade_in * 1.4, f);"), "missing far-horizon wrap fade on fog_wide");
}

/// Where the card can't draw it, Harmonic Phase is faded in, as any look is; and it is not
/// waited for without end.
#[test]
fn without_a_card_harmonic_phase_stands_in() {
    use crate::flow::Flow;
    use crate::scenes::{AURORA, HORIZON, PHASE};
    let mut flow = Flow::default();
    for n in 0..60 {
        assert_eq!(flow.look_after(10.0 + n as f64 / 60.0, AURORA), AURORA);
    }
    assert_eq!(flow.look_after(11.0, HORIZON), AURORA, "what there was, until the card is ready");
    for n in 0..100 {
        flow.look_after(11.0 + n as f64 / 60.0, HORIZON);
    }
    assert_eq!(flow.look_after(12.7, HORIZON), PHASE);
}

/// A zero-width or zero-height viewport never reaches the shader (where `u_size` divides).
#[test]
fn paint_skips_zero_size_viewport() {
    use std::num::NonZeroU32;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static USED: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "system" fn get_string(_: u32) -> *const u8 {
        b"3.3.0\0".as_ptr()
    }
    unsafe extern "system" fn get_integerv(_: u32, out: *mut i32) {
        unsafe { *out = 0 };
    }
    unsafe extern "system" fn use_program(_: u32) {
        USED.fetch_add(1, Ordering::SeqCst);
    }

    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function(|name| match name {
            "glGetString" => get_string as *const _,
            "glGetIntegerv" => get_integerv as *const _,
            "glUseProgram" => use_program as *const _,
            _ => std::ptr::null(),
        })
    });
    let h = Horizon::default();
    let places = Places { past: None, rows: None, size: None, scale: None, time: None, sound: None, alive: None, light: None, strength: None, colors: None, glint: None, ribbons: None };
    h.shared.locked().card = Card::Ready {
        program: glow::NativeProgram(NonZeroU32::new(1).unwrap()),
        vao: glow::NativeVertexArray(NonZeroU32::new(2).unwrap()),
        at: places,
        drawn: 0,
    };
    USED.store(0, Ordering::SeqCst);
    for size in [egui::vec2(0.0, 0.0), egui::vec2(0.0, 100.0), egui::vec2(100.0, 0.0)] {
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, size);
        let info = egui::PaintCallbackInfo { viewport, clip_rect: viewport, pixels_per_point: 1.0, screen_size_px: [200, 200] };
        h.shared.locked().paint(&gl, &info, 0);
    }
    assert_eq!(USED.load(Ordering::SeqCst), 0);
}

/// The shader avoids `pow(0.0, y)` (undefined in GLSL ES 3.00 / ANGLE D3D drivers).
#[test]
fn the_shader_never_raises_zero_to_a_power() {
    let text = include_str!("horizon.glsl");
    for bad in ["pow(1.0 - under", "pow(1.0 - a", "pow(1.0 - away"] {
        assert!(!text.contains(bad), "undefined pow(0.0, y) via {bad}");
    }
}

/// A GL error transitions to `Card::Failed` and frees its program, VAO and texture handles.
#[test]
fn gl_error_frees_handles_on_card_failed() {
    use std::ffi::c_void;
    use std::num::NonZeroU32;
    use std::sync::atomic::{AtomicU32, Ordering};

    static DEL_PROG: AtomicU32 = AtomicU32::new(0);
    static DEL_VAO: AtomicU32 = AtomicU32::new(0);
    static DEL_TEX: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn get_string(_: u32) -> *const u8 { b"3.3.0\0".as_ptr() }
    unsafe extern "system" fn get_integerv(_: u32, out: *mut i32) { unsafe { *out = 0 }; }
    unsafe extern "system" fn nop1(_: u32) {}
    unsafe extern "system" fn nop2(_: u32, _: u32) {}
    unsafe extern "system" fn nop_ps(_: u32, _: i32) {}
    unsafe extern "system" fn nop_sub(_: u32, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32, _: u32, _: *const c_void) {}
    unsafe extern "system" fn nop_draw(_: u32, _: i32, _: i32, _: i32) {}
    unsafe extern "system" fn get_error() -> u32 { glow::OUT_OF_MEMORY }
    unsafe extern "system" fn del_prog(p: u32) { DEL_PROG.store(p, Ordering::SeqCst); }
    unsafe extern "system" fn del_vaos(n: i32, p: *const u32) { if n > 0 { DEL_VAO.store(unsafe { *p }, Ordering::SeqCst); } }
    unsafe extern "system" fn del_texs(n: i32, p: *const u32) { if n > 0 { DEL_TEX.store(unsafe { *p }, Ordering::SeqCst); } }

    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function(|name| match name {
            "glGetString" => get_string as *const _,
            "glGetIntegerv" => get_integerv as *const _,
            "glUseProgram" | "glBindVertexArray" | "glActiveTexture" => nop1 as *const _,
            "glBindTexture" | "glBindBuffer" => nop2 as *const _,
            "glPixelStorei" => nop_ps as *const _,
            "glTexSubImage2D" => nop_sub as *const _,
            "glDrawArraysInstanced" => nop_draw as *const _,
            "glGetError" => get_error as *const _,
            "glDeleteProgram" => del_prog as *const _,
            "glDeleteVertexArrays" => del_vaos as *const _,
            "glDeleteTextures" => del_texs as *const _,
            _ => std::ptr::null(),
        })
    });
    let h = Horizon::default();
    let places = Places { past: None, rows: None, size: None, scale: None, time: None, sound: None, alive: None, light: None, strength: None, colors: None, glint: None, ribbons: None };
    {
        let mut s = h.shared.locked();
        s.card = Card::Ready {
            program: glow::NativeProgram(NonZeroU32::new(11).unwrap()),
            vao: glow::NativeVertexArray(NonZeroU32::new(22).unwrap()),
            at: places,
            drawn: 0,
        };
        s.texture = Some(glow::NativeTexture(NonZeroU32::new(33).unwrap()));
    }
    DEL_PROG.store(0, Ordering::SeqCst);
    DEL_VAO.store(0, Ordering::SeqCst);
    DEL_TEX.store(0, Ordering::SeqCst);
    let viewport = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0));
    let info = egui::PaintCallbackInfo { viewport, clip_rect: viewport, pixels_per_point: 1.0, screen_size_px: [100, 100] };
    h.shared.locked().paint(&gl, &info, 0);
    assert!(h.failed());
    assert!(h.shared.locked().texture.is_none());
    assert_eq!((DEL_PROG.load(Ordering::SeqCst), DEL_VAO.load(Ordering::SeqCst), DEL_TEX.load(Ordering::SeqCst)), (11, 22, 33));
}

/// However fast it strikes, Liquid Horizon stays within three general flashes a second
/// (opposing luminance swings of at least 0.10 in any 1 s window).
#[test]
fn never_more_than_three_flashes_a_second() {
    let mut h = Horizon::default();
    let mut lum = Vec::with_capacity(300);
    for n in 0..300 {
        let now = 5.0 + n as f64 / 60.0;
        let on = if n % 6 < 3 { 1.0 } else { 0.0 };
        let heard = Heard { left: [on; BANDS], right: [on; BANDS], hit: on, low_hit: on, kick: on, heavy: on, body: on, alive: 1.0, ..Heard::SILENCE };
        h.step(now, 1.0 / 60.0, &heard, false);
        let s = h.shared.locked();
        // Whole-frame brightness proxy matching horizon.glsl's horizon glow and ribbon body.
        let glow = (0.12 + 0.24 * s.sound[1] + 0.05 * s.sound[2]) * 0.25;
        let ribbons = RIBBONS as usize;
        let mut rib = 0.0f32;
        for r in 0..ribbons {
            let away = (ribbons - 1 - r) as f32 / ribbons as f32;
            let f = (1.0 - away).max(0.0);
            let fog = (0.18 + 0.82 * f) * f.sqrt() * (away / (1.4 / ribbons as f32)).clamp(0.0, 1.0);
            let back = (away * (ROWS - 3) as f32) as usize;
            let row = &s.rows[(s.head + ROWS - back) % ROWS];
            let avg_h = row.iter().map(|c| c[0]).sum::<f32>() / ACROSS as f32;
            let avg_hit = row.iter().map(|c| c[1]).sum::<f32>() / ACROSS as f32;
            rib += fog * (0.15 + 0.15 * (0.35 + avg_h) + 0.10 * avg_hit);
        }
        lum.push((glow + rib / ribbons as f32).clamp(0.0, 1.0));
    }
    // Count opposing swings >= 0.10 (one flash = rise >= 0.10 followed by fall >= 0.10, or vice versa).
    for win in lum.windows(60) {
        let (mut flashes, mut dir, mut anchor) = (0usize, 0i8, win[0]);
        for &v in &win[1..] {
            if dir == 0 {
                if v - anchor >= 0.10 { (dir, anchor) = (1, v); }
                else if anchor - v >= 0.10 { (dir, anchor) = (-1, v); }
            } else if dir > 0 {
                if v > anchor { anchor = v; }
                else if anchor - v >= 0.10 { flashes += 1; (dir, anchor) = (-1, v); }
            } else if v < anchor {
                anchor = v;
            } else if v - anchor >= 0.10 {
                flashes += 1;
                (dir, anchor) = (1, v);
            }
        }
        assert!(flashes <= 3, "{flashes} flashes in 1 s window (range {:.3}..{:.3})", win.iter().copied().fold(f32::MAX, f32::min), win.iter().copied().fold(f32::MIN, f32::max));
    }
}

/// The 2.4 s history rolls kicks cleanly across the full ribbon depth without adding
/// sampling delay, thins ribbons on narrow mini strips, and stays calm under reduced motion.
#[test]
fn camera_rolls_kicks_across_full_history_without_extra_delay() {
    assert!(ROW_EVERY < 0.020, "row step {ROW_EVERY} s grew past 20 ms");
    let mut h = Horizon::default();
    let kick = Heard { left: [0.8; BANDS], right: [0.8; BANDS], kick: 1.0, heavy: 1.0, body: 0.7, alive: 1.0, ..Heard::SILENCE };
    let calm = Heard { left: [0.1; BANDS], right: [0.1; BANDS], alive: 1.0, ..Heard::SILENCE };
    let fps = 60.0;
    let total = (1.8 * fps) as usize;
    for n in 0..=total {
        let now = 10.0 + n as f64 / fps;
        h.step(now, 1.0 / fps as f32, if n < 4 { &kick } else { &calm }, false);
    }
    let s = h.shared.locked();
    let expected_back = (1.8 - 2.0 / fps) / ROW_EVERY;
    let peak_back = (0..ROWS).max_by(|a, b| s.rows[(s.head + ROWS - a) % ROWS][ACROSS / 2][0].total_cmp(&s.rows[(s.head + ROWS - b) % ROWS][ACROSS / 2][0])).unwrap();
    assert!((peak_back as f64 - expected_back).abs() < 6.0, "kick at row {peak_back}, expected ~{expected_back:.1}");
    assert_eq!(ribbons_for(1920, 1080, 1.0), RIBBONS);
    assert!((12..=14).contains(&ribbons_for(600, 62, 1.0)));
    let mut still_h = Horizon::default();
    for n in 0..60 {
        still_h.step(10.0 + n as f64 / 60.0, 1.0 / 60.0, &kick, true);
    }
    assert_eq!(still_h.shared.locked().sound[2], 0.0);
}

/// Video Mode / Now Playing containers (standard 1122x153, compact 1122x96 at 720p/150% DPI,
/// and 1080p wide 1780x190) preserve elevated 35 deg oblique framing, >= 0.62 normalized depth
/// (~0.634 computed), breathable >= 4.2 pt ribbon spacing (~4.62-4.68 pt computed), and
/// >= 0.06 top-crest headroom without touching Theater Mode (including 32:9 ultrawide 3840x1080,
/// 5120x1440, and short-wide 1600x500) or collapsing tiny mini strips (ramping across 54..82 pt).
#[test]
fn video_mode_keeps_oblique_depth_and_never_collapses_linear() {
    // Theater / full-window baselines (including 32:9 ultrawide and 1600x500) stay strictly
    // pure 30 deg with wide_strip == 0.0, mini == 0.0, fy == 1.1778, and full 40 ribbons.
    for (w, h, s) in [
        (1280, 800, 1.0),
        (1920, 1080, 1.0),
        (1920, 1200, 1.5),
        (2560, 1080, 1.0),
        (3440, 1440, 1.0),
        (3840, 1080, 1.0),
        (3840, 1080, 2.0),
        (5120, 1440, 1.0),
        (5120, 1440, 2.0),
        (1600, 500, 1.0),
        (1600, 500, 1.5),
    ] {
        let cam = camera_for(w, h, s);
        assert_eq!(cam.wide_strip, 0.0, "{w}x{h}@{s} wide_strip");
        assert_eq!(cam.mini, 0.0, "{w}x{h}@{s} mini");
        assert!((cam.pitch_deg - PITCH_DEG).abs() < 1e-4, "{w}x{h}@{s} pitch={}", cam.pitch_deg);
        assert!((cam.fy - 1.1778).abs() < 1e-4, "{w}x{h}@{s} fy={}", cam.fy);
        assert_eq!(cam.ribbons, RIBBONS, "{w}x{h}@{s} ribbons");
        assert!(cam.far_headroom > 0.20, "{w}x{h}@{s} headroom={}", cam.far_headroom);
    }
    // Now Playing / Video Mode strips: standard (1122x153), no-lyrics (1122x176 & 1780x230),
    // compact (1122x96 & 150% DPI), and 1080p wide (1780x190) keep full 35 deg oblique elevation,
    // >= 0.62 normalized vertical ground depth (~0.634), >= 4.2 pt average spacing (~4.62-4.68 pt),
    // and >= 0.06 top-edge headroom.
    for (label, w, h, s) in [
        ("standard-1280x800", 1122, 153, 1.0),
        ("no-lyrics-1280x800", 1122, 176, 1.0),
        ("no-lyrics-max-230pt", 1780, 230, 1.0),
        ("compact-720p", 1122, 96, 1.0),
        ("compact-150dpi", 1683, 144, 1.5),
        ("wide-1080p", 1780, 190, 1.0),
    ] {
        let cam = camera_for(w, h, s);
        assert_eq!(cam.wide_strip, 1.0, "{label}: wide_strip={}", cam.wide_strip);
        assert_eq!(cam.mini, 0.0, "{label}: must not collapse into mini-strip ({})", cam.mini);
        assert!((cam.pitch_deg - WIDE_PITCH_DEG).abs() < 1e-4, "{label}: pitch={}", cam.pitch_deg);
        assert!(cam.fy > 1.40, "{label}: fy={} too narrow for wide strip", cam.fy);
        let depth_frac = cam.near_y - cam.far_y;
        assert!(depth_frac >= 0.62, "{label}: depth_frac={depth_frac:.3}");
        assert!(cam.avg_gap_pt >= 4.2, "{label}: avg_gap_pt={:.2}", cam.avg_gap_pt);
        assert!(cam.far_headroom >= 0.06, "{label}: far crests clip top edge (headroom={:.3})", cam.far_headroom);
        assert!(cam.wave_world >= 0.88, "{label}: wave_world={} too flat", cam.wave_world);
    }
    // Compact Video Mode (96 pt) gets strong extra wave relief compared to standard (153 pt).
    assert!(camera_for(1122, 96, 1.0).wave_world > camera_for(1122, 153, 1.0).wave_world + 0.15);
    // Tiny mini-strip (600x62 Settings preview, inside the 54..82 pt ramp): clean 12 ribbons, stays oblique (>= 24 deg).
    let mini = camera_for(600, 62, 1.0);
    assert!(mini.mini > 0.5 && mini.pitch_deg >= MINI_PITCH_DEG - 1e-3 && mini.pitch_deg <= WIDE_PITCH_DEG);
    assert_eq!(mini.ribbons, 12);
    assert!(mini.far_headroom > 0.03);
    // Small non-wide areas stay pure 30 deg baseline (wide_strip == 0, mini == 0).
    for (w, h) in [(240, 120), (300, 150)] {
        let cam = camera_for(w, h, 1.0);
        assert_eq!((cam.wide_strip, cam.mini), (0.0, 0.0), "{w}x{h}");
        assert!((cam.pitch_deg - PITCH_DEG).abs() < 1e-4);
    }
    // Degenerate / tiny viewports remain finite and safe.
    for (w, h, s) in [(0, 0, 1.0), (1, 1, 0.0), (10, 1000, 2.0), (4000, 10, 1.0)] {
        let cam = camera_for(w, h, s);
        assert!(cam.pitch_deg.is_finite() && cam.far_y.is_finite() && cam.avg_gap_pt.is_finite());
        assert!((12..=RIBBONS).contains(&cam.ribbons));
    }
}
