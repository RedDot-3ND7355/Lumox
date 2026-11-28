//! Lumox's neon layer on the GPU: rims, beams and their glow (step 1),
//! frosted glass (step 2) and CSS-exact gradients (step 3).
//!
//! The mockups draw their rims with a CSS conic-gradient border and a blurred
//! copy behind it. egui can't do either, so Lumox used to build each rim from
//! hundreds of short line segments with stacked, widening strokes for the
//! glow. This draws the same thing per pixel instead, the way LumoxSetup does:
//! a rounded-rect distance field, the colour picked by angle from a small
//! colour table, a crisp 1.5 pt rim and a real gaussian glow.
//!
//! `ui::conic_stroke` calls `rim()`; when the shader isn't available (it
//! failed to compile on some old driver) it falls back to the segment code.

use std::sync::{Arc, OnceLock};

use egui::{Color32, Rect};
use egui_glow::glow::{self, HasContext};

/// Colour-table size: the rim's gradient sampled around one turn.
const LUT: usize = 64;

const VERTEX: &str = r#"
const vec2 POS[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
void main() { gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0); }
"#;

const FRAGMENT: &str = r#"
uniform vec2 u_px;        // framebuffer size, pixels
uniform float u_ppp;      // pixels per point
uniform vec4 u_rect;      // the rim's rect: x, y, w, h (points)
uniform float u_radius;
uniform float u_spin;     // turns, clockwise
uniform float u_glow;     // glow strength (0 = none), breathing included
uniform vec4 u_lut[64];   // premultiplied colours around one turn
out vec4 o;

float sdRound(vec2 p, vec4 r, float rad) {
    vec2 c = r.xy + r.zw * 0.5;
    vec2 q = abs(p - c) - (r.zw * 0.5 - rad);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rad;
}

vec4 lut(float t) {
    float x = fract(t) * 64.0;
    int i = int(floor(x)) % 64;
    return mix(u_lut[i], u_lut[(i + 1) % 64], fract(x));
}

void main() {
    vec2 p = vec2(gl_FragCoord.x, u_px.y - gl_FragCoord.y) / u_ppp;
    vec2 c = u_rect.xy + u_rect.zw * 0.5;
    // CSS conic angles start at the top and go clockwise.
    float a = atan(p.x - c.x, -(p.y - c.y)) / 6.2831853;
    vec4 col = lut(a - u_spin);
    float d = sdRound(p, u_rect, u_radius);
    // Distance from the rim's centre line (0.75 pt inside the edge).
    float line = abs(d + 0.75);
    float rim = clamp(0.5 - (line - 0.75) * u_ppp, 0.0, 1.0);
    // The blurred copy: a gaussian on both sides of the line.
    float glow = u_glow * (0.30 * exp(-pow(line / 4.0, 2.0)) + 0.14 * exp(-pow(line / 10.0, 2.0)));
    float k = clamp(rim + glow, 0.0, 1.0);
    o = col * k;
}
"#;

pub struct Neon {
    program: glow::Program,
    vao: glow::VertexArray,
    /// Frosted glass: the blur program, and where the backdrop is copied to.
    blur: glow::Program,
    backdrop: std::sync::Mutex<Option<Backdrop>>,
    /// Step 3: CSS linear gradients (None if it didn't compile).
    gradient: Option<glow::Program>,
}

/// A texture (and framebuffer) holding a copy of what's behind a panel.
struct Backdrop {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    size: (i32, i32),
}

static NEON: OnceLock<Option<Arc<Neon>>> = OnceLock::new();

/// Build the shader once, on Lumox's OpenGL context. If it fails, Lumox keeps
/// drawing rims the old way.
pub fn init(gl: &glow::Context) {
    NEON.get_or_init(|| {
        // LUMOX_NO_SHADERS=1 starts Lumox with the fallback drawing, to check
        // what machines without the shaders see.
        if std::env::var_os("LUMOX_NO_SHADERS").is_some_and(|v| v != "0") {
            tracing::info!("LUMOX_NO_SHADERS set: using the fallback drawing");
            return None;
        }
        init_shaders(gl)
    });
}

fn init_shaders(gl: &glow::Context) -> Option<Arc<Neon>> {
    match Neon::new(gl) {
        Ok(n) => Some(Arc::new(n)),
        Err(e) => {
            tracing::warn!("Neon shader unavailable, using the fallback rims: {e}");
            None
        }
    }
}

fn get() -> Option<Arc<Neon>> {
    NEON.get().and_then(|n| n.clone())
}

impl Neon {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let program = compile(gl, FRAGMENT)?;
        let blur = compile(gl, BLUR)?;
        // SAFETY: plain object creation on the current context.
        let vao = unsafe { gl.create_vertex_array()? };
        let gradient = compile(gl, GRADIENT)
            .map_err(|e| tracing::warn!("Gradient shader unavailable: {e}"))
            .ok();
        Ok(Self {
            program,
            vao,
            blur,
            backdrop: std::sync::Mutex::new(None),
            gradient,
        })
    }

    fn paint(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo, r: &RimParams) {
        let px = info.screen_size_px;
        // SAFETY: uniforms and one 3-vertex draw with our own program and VAO;
        // egui_glow restores its own state after callbacks.
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            let u = |name: &str| gl.get_uniform_location(self.program, name);
            gl.uniform_2_f32(u("u_px").as_ref(), px[0] as f32, px[1] as f32);
            gl.uniform_1_f32(u("u_ppp").as_ref(), info.pixels_per_point);
            let rect = r.rect;
            gl.uniform_4_f32(
                u("u_rect").as_ref(),
                rect.left(),
                rect.top(),
                rect.width(),
                rect.height(),
            );
            gl.uniform_1_f32(u("u_radius").as_ref(), r.radius);
            gl.uniform_1_f32(u("u_spin").as_ref(), r.spin);
            gl.uniform_1_f32(u("u_glow").as_ref(), r.glow);
            gl.uniform_4_f32_slice(u("u_lut").as_ref(), &r.lut);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

fn compile(gl: &glow::Context, fragment: &str) -> Result<glow::Program, String> {
    let header = if gl.version().is_embedded {
        "#version 300 es\nprecision highp float;\n"
    } else {
        "#version 330\n"
    };
    // SAFETY: plain shader and program creation on the current context.
    unsafe {
        let program = gl.create_program()?;
        for (kind, src) in [
            (glow::VERTEX_SHADER, VERTEX),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{header}{src}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        Ok(program)
    }
}

struct RimParams {
    rect: Rect,
    radius: f32,
    spin: f32,
    glow: f32,
    lut: Vec<f32>,
}

/// Draw a conic rim (and its glow) around `rect`. `color_at(f)` gives the
/// colour at turn `f` (0 = top, clockwise) before spinning. Returns false
/// when the shader isn't available, so the caller can draw it another way.
pub fn rim(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    spin: f32,
    glow: f32,
    color_at: &dyn Fn(f32) -> Color32,
) -> bool {
    let Some(neon) = get() else { return false };
    // Fade with the panel it belongs to (ui.set_opacity).
    let opacity = painter.opacity();
    if opacity <= 0.0 {
        return true;
    }
    let mut lut = Vec::with_capacity(LUT * 4);
    for k in 0..LUT {
        let c = color_at(k as f32 / LUT as f32).gamma_multiply(opacity);
        // Color32 is already premultiplied.
        lut.extend_from_slice(&[
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            c.a() as f32 / 255.0,
        ]);
    }
    let params = Arc::new(RimParams {
        rect,
        radius: radius.min(rect.width() / 2.0).min(rect.height() / 2.0),
        spin,
        glow,
        lut,
    });
    // Room for the glow around the rim.
    let area = rect.expand(if glow > 0.01 { 34.0 } else { 2.0 });
    painter.add(egui::PaintCallback {
        rect: area,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
            neon.paint(p.gl(), &info, &params);
        })),
    });
    true
}

// ── Step 2: frosted glass ────────────────────────────────────────────────────

/// Blurs the copied backdrop inside a rounded rect: 48 samples on a golden-
/// angle spiral, so a soft, even blur in one pass.
const BLUR: &str = r#"
uniform vec2 u_px;
uniform float u_ppp;
uniform vec4 u_rect;       // panel, points
uniform float u_radius;
uniform vec4 u_region;     // copied area: x, y (from bottom), w, h, pixels
uniform vec2 u_tex;        // texture size, pixels
uniform float u_blur;      // blur radius, pixels
uniform float u_opacity;   // the panel's fade
uniform sampler2D u_backdrop;
out vec4 o;

float sdRound(vec2 p, vec4 r, float rad) {
    vec2 c = r.xy + r.zw * 0.5;
    vec2 q = abs(p - c) - (r.zw * 0.5 - rad);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rad;
}

void main() {
    vec2 p = vec2(gl_FragCoord.x, u_px.y - gl_FragCoord.y) / u_ppp;
    float d = sdRound(p, u_rect, u_radius);
    float mask = clamp(0.5 - d * u_ppp, 0.0, 1.0);
    if (mask <= 0.0) discard;
    vec2 base = gl_FragCoord.xy - u_region.xy;
    vec3 sum = vec3(0.0);
    float total = 0.0;
    for (int i = 0; i < 48; i++) {
        float f = (float(i) + 0.5) / 48.0;
        float r = sqrt(f) * u_blur;
        float a = float(i) * 2.39996323;
        vec2 q = base + vec2(cos(a), sin(a)) * r;
        q = clamp(q, vec2(0.5), u_region.zw - 0.5);
        float w = exp(-2.0 * f);
        sum += texture(u_backdrop, q / u_tex).rgb * w;
        total += w;
    }
    o = vec4(sum / total, 1.0) * (mask * u_opacity);
}
"#;

struct GlassParams {
    rect: Rect,
    radius: f32,
    blur: f32,
    opacity: f32,
}

impl Neon {
    fn paint_glass(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo, g: &GlassParams) {
        let ppp = info.pixels_per_point;
        let [sw, sh] = info.screen_size_px;
        let (sw, sh) = (sw as i32, sh as i32);
        // The area to copy: the panel plus the blur's reach, in pixels from
        // the bottom-left, kept on screen.
        let reach = g.blur.ceil() as i32 + 2;
        let x0 = ((g.rect.left() * ppp) as i32 - reach).max(0);
        let x1 = ((g.rect.right() * ppp).ceil() as i32 + reach).min(sw);
        let y0 = ((sh as f32 - g.rect.bottom() * ppp) as i32 - reach).max(0);
        let y1 = ((sh as f32 - g.rect.top() * ppp).ceil() as i32 + reach).min(sh);
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0 || h <= 0 {
            return;
        }
        let Ok(mut slot) = self.backdrop.lock() else {
            return;
        };
        // SAFETY: GL calls on the current context; every binding and the
        // scissor state we change is put back before returning.
        unsafe {
            // (Re)allocate the copy texture when it's too small.
            let needs = slot.as_ref().map_or(true, |b| b.size.0 < w || b.size.1 < h);
            if needs {
                if let Some(old) = slot.take() {
                    gl.delete_framebuffer(old.fbo);
                    gl.delete_texture(old.tex);
                }
                let size = (w.max(sw / 2).min(sw.max(1)), h.max(sh / 2).min(sh.max(1)));
                let (Ok(tex), Ok(fbo)) = (gl.create_texture(), gl.create_framebuffer()) else {
                    return;
                };
                let prev_tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    size.0,
                    size.1,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                for (k, v) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
                gl.bind_texture(glow::TEXTURE_2D, prev_tex);
                let prev_draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(
                    glow::DRAW_FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(tex),
                    0,
                );
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
                *slot = Some(Backdrop { fbo, tex, size });
            }
            let Some(b) = slot.as_ref() else { return };

            // Copy what's on screen behind the panel.
            let prev_draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let prev_read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_draw);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(b.fbo));
            gl.blit_framebuffer(
                x0,
                y0,
                x1,
                y1,
                0,
                0,
                w,
                h,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_read);
            if scissor {
                gl.enable(glow::SCISSOR_TEST);
            }

            // Draw it back, blurred, inside the panel's shape.
            gl.use_program(Some(self.blur));
            gl.bind_vertex_array(Some(self.vao));
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE0);
            let prev_tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
            gl.bind_texture(glow::TEXTURE_2D, Some(b.tex));
            let u = |name: &str| gl.get_uniform_location(self.blur, name);
            gl.uniform_2_f32(u("u_px").as_ref(), sw as f32, sh as f32);
            gl.uniform_1_f32(u("u_ppp").as_ref(), ppp);
            let r = g.rect;
            gl.uniform_4_f32(
                u("u_rect").as_ref(),
                r.left(),
                r.top(),
                r.width(),
                r.height(),
            );
            gl.uniform_1_f32(u("u_radius").as_ref(), g.radius);
            gl.uniform_4_f32(
                u("u_region").as_ref(),
                x0 as f32,
                y0 as f32,
                w as f32,
                h as f32,
            );
            gl.uniform_2_f32(u("u_tex").as_ref(), b.size.0 as f32, b.size.1 as f32);
            gl.uniform_1_f32(u("u_blur").as_ref(), g.blur);
            gl.uniform_1_f32(u("u_opacity").as_ref(), g.opacity);
            gl.uniform_1_i32(u("u_backdrop").as_ref(), 0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_texture(glow::TEXTURE_2D, prev_tex);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

/// Frosted glass: draw a blurred copy of whatever is behind `rect` (the page,
/// other chrome) inside its rounded shape. The caller then lays its tint on
/// top. Returns false when there's no shader or blur is off, so the caller
/// keeps its opaque fill.
pub fn glass(painter: &egui::Painter, rect: Rect, radius: f32) -> bool {
    let Some(neon) = get() else { return false };
    let amount = crate::ui::glass_blur_amount();
    if amount <= 0.0 || rect.width() < 4.0 || rect.height() < 4.0 || painter.opacity() <= 0.0 {
        return false;
    }
    let params = Arc::new(GlassParams {
        rect,
        radius: radius.min(rect.width() / 2.0).min(rect.height() / 2.0),
        blur: amount * painter.ctx().pixels_per_point(),
        opacity: painter.opacity(),
    });
    painter.add(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
            neon.paint_glass(p.gl(), &info, &params);
        })),
    });
    true
}

// ── Step 3: gradients ────────────────────────────────────────────────────────

/// A rounded rect filled with a CSS `linear-gradient(<angle>deg, …)`: the same
/// gradient line length, evenly spaced stops and premultiplied interpolation
/// as the browser, with an anti-aliased edge from the distance field.
const GRADIENT: &str = r#"
uniform vec2 u_px;
uniform float u_ppp;
uniform vec4 u_rect;
uniform float u_radius;
uniform vec2 u_dir;        // gradient direction (y down)
uniform float u_len;       // CSS gradient line length, points
uniform int u_n;           // number of stops (2..16)
uniform float u_opacity;
uniform vec4 u_stops[16];  // premultiplied
out vec4 o;

float sdRound(vec2 p, vec4 r, float rad) {
    vec2 c = r.xy + r.zw * 0.5;
    vec2 q = abs(p - c) - (r.zw * 0.5 - rad);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rad;
}

void main() {
    vec2 p = vec2(gl_FragCoord.x, u_px.y - gl_FragCoord.y) / u_ppp;
    float d = sdRound(p, u_rect, u_radius);
    float mask = clamp(0.5 - d * u_ppp, 0.0, 1.0);
    if (mask <= 0.0) discard;
    vec2 c = u_rect.xy + u_rect.zw * 0.5;
    float t = clamp(dot(p - c, u_dir) / max(u_len, 0.001) + 0.5, 0.0, 1.0);
    float x = t * float(u_n - 1);
    int i = min(int(floor(x)), u_n - 2);
    vec4 col = mix(u_stops[i], u_stops[i + 1], x - float(i));
    o = col * (mask * u_opacity);
}
"#;

struct GradientParams {
    rect: Rect,
    radius: f32,
    dir: [f32; 2],
    len: f32,
    opacity: f32,
    stops: Vec<f32>,
    n: i32,
}

impl Neon {
    fn paint_gradient(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        g: &GradientParams,
    ) {
        let Some(program) = self.gradient else { return };
        let px = info.screen_size_px;
        // SAFETY: uniforms and one 3-vertex draw with our own program and VAO.
        unsafe {
            gl.use_program(Some(program));
            gl.bind_vertex_array(Some(self.vao));
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            let u = |name: &str| gl.get_uniform_location(program, name);
            gl.uniform_2_f32(u("u_px").as_ref(), px[0] as f32, px[1] as f32);
            gl.uniform_1_f32(u("u_ppp").as_ref(), info.pixels_per_point);
            let r = g.rect;
            gl.uniform_4_f32(
                u("u_rect").as_ref(),
                r.left(),
                r.top(),
                r.width(),
                r.height(),
            );
            gl.uniform_1_f32(u("u_radius").as_ref(), g.radius);
            gl.uniform_2_f32(u("u_dir").as_ref(), g.dir[0], g.dir[1]);
            gl.uniform_1_f32(u("u_len").as_ref(), g.len);
            gl.uniform_1_i32(u("u_n").as_ref(), g.n);
            gl.uniform_1_f32(u("u_opacity").as_ref(), g.opacity);
            gl.uniform_4_f32_slice(u("u_stops").as_ref(), &g.stops);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

/// Fill a rounded rect with a CSS-style `linear-gradient(<angle>deg, colors…)`
/// on the GPU. Returns false when the shader isn't available.
pub fn gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    angle_deg: f32,
    colors: &[Color32],
) -> bool {
    let Some(neon) = get() else { return false };
    if neon.gradient.is_none() || colors.is_empty() || !rect.is_positive() {
        return false;
    }
    // Up to 16 evenly spaced stops; longer lists are resampled.
    let picked: Vec<Color32> = if colors.len() == 1 {
        vec![colors[0], colors[0]]
    } else if colors.len() <= 16 {
        colors.to_vec()
    } else {
        (0..16)
            .map(|k| crate::ui::gradient_at(colors, k as f32 / 15.0))
            .collect()
    };
    let mut stops = Vec::with_capacity(16 * 4);
    for c in &picked {
        stops.extend_from_slice(&[
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            c.a() as f32 / 255.0,
        ]);
    }
    stops.resize(16 * 4, 0.0);
    let a = angle_deg.to_radians();
    // CSS: 0deg points up, 90deg right; the line spans the box's corners.
    let dir = [a.sin(), -a.cos()];
    let len = (rect.width() * a.sin()).abs() + (rect.height() * a.cos()).abs();
    let params = Arc::new(GradientParams {
        rect,
        radius: radius
            .min(rect.width() / 2.0)
            .min(rect.height() / 2.0)
            .max(0.0),
        dir,
        len,
        opacity: painter.opacity(),
        stops,
        n: picked.len() as i32,
    });
    painter.add(egui::PaintCallback {
        rect: rect.expand(1.0),
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
            neon.paint_gradient(p.gl(), &info, &params);
        })),
    });
    true
}
