// The Liquid Horizon's ribbons (see `horizon.rs`). One strip of silk after another, from
// the horizon to the front, each the sound as it was when it was that far away, seen from
// a raised oblique camera (30 deg on full windows including 32:9 ultrawide Theater, adapting
// smoothly in wide Now Playing / Video Mode strips <= 240 pt tall with analytical foreground
// silhouette occlusion that preserves Clear glass and picture backdrops).
// Compiled twice: with VERTEX defined, and without.

const int RIBBONS = 40;
const int STEPS = 160;
// The last instance is not a ribbon but the light along the horizon.

uniform sampler2D u_past;      // each moment's heights: across, and back in time
uniform vec2 u_rows;           // the newest row, and how far on to the next we are
uniform vec2 u_size;           // the picture's size in pixels
uniform float u_scale;         // pixels to a point
uniform float u_time;
uniform vec4 u_sound;          // heaviness, body, hit, brightness
uniform float u_alive;
uniform float u_light;         // 1: ink on a light ground
uniform float u_strength;
uniform vec3 u_colors[5];
uniform vec3 u_glint;
uniform float u_ribbons;       // ribbons drawn this viewport (<= RIBBONS)

const float ROWS = 160.0;
const float PITCH_DEG = 30.0;
const float WIDE_PITCH_DEG = 35.0;
const float MINI_PITCH_DEG = 24.0;
const float TAU = 6.2831853;

#ifdef VERTEX

out float v_down;   // pixels below the crest
flat out float v_ribbon;
flat out float v_wide;   // 0: Theater / full window, 1: wide Now Playing / Video Mode strip
flat out float v_aspect; // viewport width / height
out vec3 v_occlude;      // highest nearer crest pixel Y: solid, pre-front, spawning front
flat out vec2 v_occ_w;   // fade-in weights for pre-front and spawning front ribbons
out vec2 v_across;  // -1 to 1 across the ribbon, and how far away it is
out vec2 v_slope;   // the crest's slope, in the picture and away from us
out vec3 v_shape;   // height, what struck, how long the light reaches down
out vec2 v_at;

vec4 past(float across, float ago) {
    // (Rows are read one by one: the newest is now, the rest lie evenly behind it.)
    float back = ago * (ROWS - 3.0);
    float row = back < u_rows.y ? 0.0 : 1.0 + floor(back - u_rows.y);
    float k = back < u_rows.y ? back / max(u_rows.y, 1e-3) : fract(back - u_rows.y);
    float u = 0.5 + 0.5 * across * 0.99;
    vec4 a = textureLod(u_past, vec2(u, (mod(u_rows.x - row + ROWS, ROWS) + 0.5) / ROWS), 0.0);
    vec4 b = textureLod(u_past, vec2(u, (mod(u_rows.x - row - 1.0 + ROWS, ROWS) + 0.5) / ROWS), 0.0);
    return mix(a, b, k);
}

// A swell that never quite stops, and breathes when nothing sounds: long waves that pass
// through each other, so it lies the same way twice on no two evenings.
float swell(float x, float away) {
    float breath = 0.5 + 0.5 * sin(u_time * 0.08 * TAU);
    float calm = sin(x * 3.7 + u_time * 0.37 + away * 4.0) * 0.5 + sin(x * 6.3 - u_time * 0.29 + away * 7.0) * 0.3 + sin(x * 1.9 + u_time * 0.17 - away * 2.0) * 0.35;
    return (0.09 + 0.08 * calm) * mix(0.8 + 0.5 * breath, 0.75, u_alive);
}

// What sounds doesn't stand in the middle: its place wanders, and one flank is higher than
// the other for a while.
float whence(float x, float away) {
    return x + (1.0 - x * x) * (0.15 * sin(u_time * 0.19 + away * 1.6) + 0.07 * sin(u_time * 0.31 - x * 2.3 + away * 3.0));
}

float height(float x, float away, float ago, float wide_strip) {
    float flank = 1.0 + 0.22 * sin(x * 2.2 + u_time * 0.23 + away * 2.2)
                      + 0.26 * wide_strip * sin(x * 3.8 + u_time * 0.25 + away * 4.2)
                      + 0.14 * wide_strip * cos(x * 6.6 - u_time * 0.31 - away * 5.6);
    // (A wave sinks gently as it leaves, staying legible across the 2.4 s horizon.)
    float raw = past(whence(x, away), ago).r * flank * (0.68 + 0.32 * exp(-2.2 * away)) + swell(x, away);
    if (wide_strip > 0.001) {
        // Preserve Theater Mode's sculpted multi-hill silhouette (especially Melody twin peaks)
        // with a smooth peak-preserving soft knee (lifts modest hills, never flat-tops at 1.0).
        float ridge = 0.055 * (0.55 + 0.45 * u_alive)
                    * (sin(x * 5.4 + u_time * 0.37 + away * 4.6) * 0.62 + cos(x * 8.8 - u_time * 0.29 - away * 6.8) * 0.38)
                    * (1.0 - 0.30 * away);
        float w_raw = max(raw + ridge, 0.0);
        float shaped = w_raw / (0.66 + 0.44 * w_raw);
        return mix(min(raw, 1.0), clamp(shaped, 0.0, 1.0), wide_strip);
    }
    return min(raw, 1.0);
}

void main() {
    int ribbons = u_ribbons > 0.5 ? int(u_ribbons + 0.5) : RIBBONS;
    float k = float(gl_VertexID / 2) / float(STEPS);
    float x = k * 2.0 - 1.0;
    bool below = (gl_VertexID & 1) == 1;
    v_ribbon = 1.0;
    // Raised oblique pinhole camera:
    // - Full windows & Theater Mode (including 32:9 ultrawide, h_pt >= 320 pt): pure 30 deg baseline, untouched.
    // - Wide Now Playing / Video Mode strips (aspect >= 5.8, h_pt <= 240 pt): elevated 35 deg
    //   oblique framing with analytical foreground silhouette occlusion (zero ground paint).
    // - Tiny mini strips (ramping across 54..82 pt, e.g. 62 pt Settings preview): gentle 24 deg compact framing.
    float h_pt = u_size.y / max(u_scale, 0.5);
    float aspect = u_size.x / max(u_size.y, 1.0);
    float wide_strip = smoothstep(2.6, 5.8, aspect) * (1.0 - smoothstep(240.0, 320.0, h_pt));
    float compact_w = wide_strip * (1.0 - smoothstep(88.0, 148.0, h_pt));
    float mini = (1.0 - smoothstep(54.0, 82.0, h_pt)) * wide_strip;
    v_wide = wide_strip;
    v_aspect = aspect;
    v_occlude = vec3(1e9);
    v_occ_w = vec2(0.0);

    float pitch = mix(radians(PITCH_DEG), radians(WIDE_PITCH_DEG), wide_strip);
    pitch = mix(pitch, radians(MINI_PITCH_DEG), mini);
    float cp = cos(pitch), sp = sin(pitch);
    const float D = 2.65;
    // Stay close to Theater Mode's sweeping 3D perspective (R=3.65) while smoothing rear spacing.
    float R = mix(3.25, 3.65, wide_strip);
    float z_mid = D * 0.45;
    float cam_y = R * sp;
    float cam_z = z_mid - R * cp;
    // Full window keeps FY=1.1778 (46 deg vFOV); wide strips frame ~63% vertical depth with
    // generous top sky headroom (>= 6%) and clean bottom margin so tall peaks never clip.
    float fy = mix(1.1778, 1.48, wide_strip);
    fy = mix(fy, 1.42, mini);
    float cy0 = -cam_y * cp - cam_z * sp;
    float cz0 =  cam_y * sp - cam_z * cp;
    float s0  = cy0 / cz0;
    float cy1 = -cam_y * cp + (D - cam_z) * sp;
    float cz1 =  cam_y * sp + (D - cam_z) * cp;
    float near_y = mix(0.90, 0.915, wide_strip);
    near_y = mix(near_y, 0.905, mini);
    float far_y  = near_y - fy * (cy1 / cz1 - s0);
    if (gl_InstanceID == ribbons) {
        // The light along the horizon (broad diffuse mist in wide strips, no straight stripe).
        v_ribbon = 0.0;
        float half_ = u_size.y * mix(0.16, 0.26, wide_strip);
        v_down = below ? half_ : -half_;
        v_across = vec2(x, 1.0);
        v_slope = vec2(0.0);
        v_shape = vec3(u_sound.y, u_sound.z, half_);
        vec2 at = vec2(0.5 + 0.5 * x, far_y + v_down / u_size.y);
        v_at = at;
        gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
        return;
    }
    float phase = fract(u_time * 0.16);
    float away = (float(ribbons - 1 - gl_InstanceID) + phase) / float(ribbons);
    // Zero added sound-to-front-ribbon delay: the spawning front ribbon reads live now (ago = 0).
    float fade_in = 1.0 / float(ribbons);
    float ago = clamp((away - fade_in) / (1.0 - fade_in), 0.0, 1.0);
    float z = away * D;
    float cy = -cam_y * cp + (z - cam_z) * sp;
    float cz =  cam_y * sp + (z - cam_z) * cp;
    float persp = cz0 / cz;
    float ground = near_y - fy * (cy / cz - s0);
    float z_f = max(away - 1.0 / float(ribbons), 0.0) * D;
    float cy_f = -cam_y * cp + (z_f - cam_z) * sp;
    float cz_f =  cam_y * sp + (z_f - cam_z) * cp;
    float ground_f = near_y - fy * (cy_f / cz_f - s0);
    float gap_px = max((ground_f - ground) * u_size.y, 2.5 * u_scale);
    // Perspective taper: clean vanishing convergence matching Theater Mode's 3D corridor.
    float wide = mix(1.08, 1.04, wide_strip) * persp * mix(1.0, 1.0 - 0.18 * away, wide_strip);
    float aspect_relief = smoothstep(7.2, 11.2, aspect) * wide_strip;
    float wave_world = mix(0.48, 0.88, wide_strip) + (0.18 * compact_w + 0.08 * aspect_relief) * (1.0 - mini);
    wave_world = mix(wave_world, 0.72, mini);
    float tall = min(u_size.y * fy * wave_world * cp / cz, u_size.x * 0.28 * persp);
    const float d = 0.03;
    float h = height(x, away, ago, wide_strip);
    float hx = (height(x + d, away, ago, wide_strip) - height(x - d, away, ago, wide_strip)) / (2.0 * d);
    float hz = (height(x, min(away + 0.03, 1.0), min(ago + 0.03, 1.0), wide_strip) - h) / 0.03;
    float slope = hx * tall / (0.5 * u_size.x * wide);
    float crest = ground * u_size.y - h * tall;
    float reach = max(gap_px * mix(2.1, 2.5, wide_strip), tall * mix(0.28 + 0.18 * h, 0.36 + 0.22 * h, wide_strip)) + mix(3.0, 3.2, wide_strip) * u_scale;
    float over = (5.0 + 7.0 * persp) * u_scale * sqrt(1.0 + slope * slope);

    // Analytical foreground-silhouette occlusion in wide strips: find the highest nearer crest
    // at this screen X so distant ribbons attenuate cleanly behind raised foreground hills
    // without painting opaque ground (100% transparent on Clear glass & picture backdrops).
    if (wide_strip > 0.001) {
        float sx = x * wide;
        float front_solid = 1e9;
        float front_pre = 1e9;
        float front_spawn = 1e9;
        float w_pre = 0.0;
        float w_spawn = 0.0;
        for (int j = 0; j < RIBBONS; j++) {
            if (j <= gl_InstanceID) continue;
            if (j >= ribbons) break;
            float away_j = (float(ribbons - 1 - j) + phase) / float(ribbons);
            float ago_j = clamp((away_j - fade_in) / (1.0 - fade_in), 0.0, 1.0);
            float z_j = away_j * D;
            float cy_j = -cam_y * cp + (z_j - cam_z) * sp;
            float cz_j =  cam_y * sp + (z_j - cam_z) * cp;
            float persp_j = cz0 / cz_j;
            float wide_j = mix(1.08, 1.04, wide_strip) * persp_j * mix(1.0, 1.0 - 0.18 * away_j, wide_strip);
            float x_j = clamp(sx / max(wide_j, 1e-4), -1.0, 1.0);
            float ground_j = near_y - fy * (cy_j / cz_j - s0);
            float tall_j = min(u_size.y * fy * wave_world * cp / cz_j, u_size.x * 0.28 * persp_j);
            float crest_j = ground_j * u_size.y - height(x_j, away_j, ago_j, wide_strip) * tall_j;
            float spawn_j = smoothstep(0.0, fade_in * 0.45, away_j);
            if (j == ribbons - 1) {
                front_spawn = crest_j;
                w_spawn = spawn_j;
            } else if (j == ribbons - 2) {
                front_pre = crest_j;
                w_pre = spawn_j;
            } else {
                front_solid = min(front_solid, crest_j);
            }
        }
        v_occlude = vec3(front_solid, front_pre, front_spawn);
        v_occ_w = vec2(w_pre, w_spawn);
    }

    v_down = below ? reach : -over;
    v_across = vec2(x, away);
    v_slope = vec2(slope, hz);
    v_shape = vec3(h, past(whence(x, away), ago).g, reach);
    vec2 at = vec2(0.5 + 0.5 * x * wide, (crest + v_down) / u_size.y);
    v_at = at;
    gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}

#else

in float v_down;
flat in float v_ribbon;
flat in float v_wide;
flat in float v_aspect;
in vec3 v_occlude;
flat in vec2 v_occ_w;
in vec2 v_across;
in vec2 v_slope;
in vec3 v_shape;
in vec2 v_at;
out vec4 o_color;

vec3 tint(float k) {
    float at = clamp(k, 0.0, 1.0) * 4.0;
    int i = int(min(at, 3.0));
    return mix(u_colors[i], u_colors[i + 1], at - float(i));
}

// How solid a mark is drawn: on a light ground more so (as `Tint::alpha`).
float solid(float a) {
    a = clamp(a, 0.0, 1.0);
    float inv = 1.0 - a;
    return mix(a, 1.0 - inv * inv, u_light);
}

// A little noise under a step of 1/255, so wide soft light shows no bands.
float grain() {
    return fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
}

void main() {
    float x = v_across.x, away = v_across.y;
    float edge = 1.0 - smoothstep(0.72, 1.0, abs(x));
    vec3 color;
    float a;
    if (v_ribbon < 0.5) {
        float y = v_down / v_shape.z;
        float wide = exp(-x * x * 3.2);
        float lit = 0.12 + 0.24 * u_sound.y + 0.05 * u_sound.z;
        float spread = mix(16.0, 4.2, v_wide);
        // Dark wide strips keep a soft distant atmospheric aura; Light wide strips keep pure paper.
        a = lit * wide * exp(-y * y * spread) * (1.0 - smoothstep(0.8, 1.0, abs(y))) * mix(1.0, mix(0.75, 0.0, u_light), v_wide);
        a += (0.05 + 0.07 * u_sound.y) * exp(-x * x * 5.0) * exp(-abs(v_down) / (1.1 * u_scale)) * (1.0 - v_wide);
        a *= edge;
        color = mix(tint(0.15 + 0.5 * abs(x)), u_glint, 0.15 + 0.25 * u_sound.w);
    } else {
        // Across the crest, not straight down: as wide on a steep slope as on the flat.
        float lean = 1.0 / sqrt(1.0 + v_slope.x * v_slope.x);
        float off = v_down * lean / u_scale;
        float f = max(1.0 - away, 0.0);
        float fade_in = 1.0 / max(u_ribbons, 12.0);
        // Lift mid-to-rear fog floor in wide strips while fading cleanly to 0 at f = 0 so the
        // farthest ribbon wraps out smoothly with zero 1-frame pop when phase resets every 6.25 s.
        float fog_full = (0.18 + 0.82 * f) * sqrt(f);
        float fog_wide = (0.58 + 0.42 * f) * sqrt(0.42 + 0.58 * f) * smoothstep(0.0, fade_in * 1.4, f);
        float fog = mix(fog_full, fog_wide, v_wide) * smoothstep(0.0, fade_in * 1.4, away);
        // Slightly crisper crests & tighter halo in wide strips keep dense ridges razor-clear.
        float half_ = mix(1.05, 0.45, away) * mix(1.0, 0.88, v_wide) + 0.45 * v_shape.y * mix(1.0, 0.78, v_wide);
        float aa = 0.7 / u_scale;
        float line = 1.0 - smoothstep(half_ - aa, half_ + aa, abs(off));
        float halo_spread = mix(2.2 + 1.8 * v_shape.y, 1.5 + 1.2 * v_shape.y, v_wide);
        float halo = exp(-abs(off) / halo_spread) * smoothstep(-5.0, -2.5, off);
        // Silk: where the fold turns towards a light that wanders slowly from side to side.
        // Gentle aspect compensation keeps silk sheen broad and smooth (never a narrow vertical streak).
        float slope_gain = mix(1.0, clamp(v_aspect / 4.5, 1.0, 1.75), v_wide);
        float turn = sin(u_time * 0.17 + away * 2.4) * 0.8;
        float face = (v_slope.x * slope_gain + 0.22 * v_slope.y - turn);
        float sheen = 1.0 / (1.0 + 5.0 * face * face);
        float under = clamp(v_down / v_shape.z, 0.0, 1.0);
        float rem = 1.0 - under;
        float body = step(0.0, off) * rem * sqrt(rem);
        // (As ink it would be a smudge: there the lines are the picture.)
        float lit = body * mix(1.0, 0.28, u_light) * (0.15 + 0.30 * sheen * (0.35 + v_shape.x) + 0.10 * v_shape.y);
        float line_w = min(0.62 + 0.32 * min(v_shape.x, 1.0) + 0.16 * v_shape.y + 0.14 * u_sound.x + 0.16 * v_wide * u_light, 1.0);
        a = lit + (1.0 - lit) * (line * line_w + halo * (0.06 + 0.12 * v_shape.y) * mix(1.0, 0.4, u_light));
        // (Silence is light: as ink on a light ground it would lie there as a slab.)
        a *= fog * edge * mix(1.0 - 0.45 * u_light, 1.0, u_alive);
        vec3 near_col = tint(abs(x) * 0.65);
        vec3 far_col = tint(0.42 + abs(x) * 0.58);
        color = mix(near_col, far_col, smoothstep(0.0, 0.85, away));
        color = mix(color, color * mix(0.55, 1.0, u_light), away * mix(0.78, 0.34, v_wide));
        color = mix(color, u_glint, clamp(line * (0.24 + 0.30 * sheen + 0.24 * v_shape.y) * (1.0 - 0.55 * away) + body * sheen * sheen * (0.08 + 0.18 * u_sound.w), 0.0, 0.72));
        if (v_wide > 0.001) {
            float pixel_y = v_at.y * u_size.y;
            float vis = (1.0 - smoothstep(-1.4 * u_scale, 0.0, pixel_y - v_occlude.x))
                      * (1.0 - v_occ_w.x * smoothstep(-1.4 * u_scale, 0.0, pixel_y - v_occlude.y))
                      * (1.0 - v_occ_w.y * smoothstep(-1.4 * u_scale, 0.0, pixel_y - v_occlude.z));
            a *= mix(1.0, vis, v_wide);
        }
    }
    if (v_wide <= 0.001) {
        // Theater Mode / full window: original Liquid Horizon compositing path.
        a = solid(a) * u_strength;
        a = clamp(a + grain() / 255.0 * step(0.004, a), 0.0, 1.0);
        o_color = vec4(color * a, a);
    } else {
        a = solid(a) * u_strength;
        // Feather luminous glow cleanly before the bottom container edge.
        a *= 1.0 - smoothstep(0.86, 0.98, v_at.y);
        a = clamp(a + grain() / 255.0 * step(0.004, a), 0.0, 1.0);
        o_color = vec4(color * a, a);
    }
}

#endif
