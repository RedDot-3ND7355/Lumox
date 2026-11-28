//! Lumox's neon layer on the GPU (step 1: rims, beams and their glow).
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
}

static NEON: OnceLock<Option<Arc<Neon>>> = OnceLock::new();

/// Build the shader once, on Lumox's OpenGL context. If it fails, Lumox keeps
/// drawing rims the old way.
pub fn init(gl: &glow::Context) {
    NEON.get_or_init(|| match Neon::new(gl) {
        Ok(n) => Some(Arc::new(n)),
        Err(e) => {
            tracing::warn!("Neon shader unavailable, using the fallback rims: {e}");
            None
        }
    });
}

fn get() -> Option<Arc<Neon>> {
    NEON.get().and_then(|n| n.clone())
}

impl Neon {
    fn new(gl: &glow::Context) -> Result<Self, String> {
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
                (glow::FRAGMENT_SHADER, FRAGMENT),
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
            let vao = gl.create_vertex_array()?;
            Ok(Self { program, vao })
        }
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
    let mut lut = Vec::with_capacity(LUT * 4);
    for k in 0..LUT {
        let c = color_at(k as f32 / LUT as f32);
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
