//! The dither: round dots on an 8 x 8 Bayer grid in the accent colour, the app's visual
//! signature. One small GPU shader draws every use, so there are no textures to build and
//! nothing to rebuild as it moves.
//!
//! A dot grows from nothing as the density under it passes its Bayer threshold, so as the
//! field drifts the dots swell and shrink rather than blink, and the edge of a lit area
//! thins out dot by dot instead of stopping on a line. Every look fades to nothing before
//! the edge of its element.
//!
//! Looks:
//! - `Canvas`: a faint, static repeat of the heart and glint behind Create and Gallery.
//! - `Band`: a soft band that waves and drifts, behind the first screen and the server banner.
//! - `Developing`: the generating tile with no preview yet. A wave sweeps across and the field
//!   fills in as the steps go by.
//! - `Loading`: a picture on its way, the same sweep at a low, even density.
//! - `Still`: a quiet grey pool of dots that does not move, for offline states.
//! - `Pool`: the same pool in the accent colour, behind the mark of an empty page.
//!
//! Reduced motion and `Still` keep the shader's clock off, so the window can rest.

use crate::state::StudioApp;
use crate::theme::StudioTheme;
use rune::{Color, El, ElementShader, ShaderSpec, el};
use std::sync::LazyLock;

/// Height of the band behind the first screen, in points.
pub const HEIGHT: f32 = 440.0;
/// One dot cell, in points.
const CELL: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Band,
    Developing(f32),
    Loading,
    Still,
    Pool,
    Canvas,
}

impl Look {
    fn id(self) -> f32 {
        match self {
            Look::Band => 0.0,
            Look::Developing(_) => 1.0,
            Look::Loading => 2.0,
            Look::Still | Look::Pool => 3.0,
            Look::Canvas => 4.0,
        }
    }
    fn progress(self) -> f32 {
        match self {
            Look::Developing(p) => p.clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

const WGSL: &str = r#"
// params: 0..3 dot colour (linear rgb, a = peak alpha), 4 cell size in points,
// 5 look, 6 progress, 7 band centre (0 to 1 down the element), 8 and 9 the centre of a
// clearing (0 to 1 across and down), 10 and 11 its radii in points (0 for none), 12 the
// band's half width as a fraction of the height.
fn bayer8(c: vec2<u32>) -> f32 {
    let x = c.x & 7u;
    let y = c.y & 7u;
    let z = x ^ y;
    let v = ((z & 1u) << 5u) | ((y & 1u) << 4u) | ((z & 2u) << 2u)
        | ((y & 2u) << 1u) | ((z & 4u) >> 1u) | ((y & 4u) >> 2u);
    return (f32(v) + 0.5) / 64.0;
}

// Slow, smooth, never repeating in view: two crossed waves on a point grid.
fn flow(q: vec2<f32>, t: f32) -> f32 {
    let a = sin(q.x * 1.6 + q.y * 0.7 - t * 0.31);
    let b = cos(q.y * 1.25 - q.x * 0.45 + t * 0.23);
    let c = sin((q.x + q.y) * 0.55 + t * 0.17);
    return clamp(0.5 + 0.28 * a * b + 0.22 * c, 0.0, 1.0);
}

fn edge(u: vec2<f32>, w: vec2<f32>) -> f32 {
    let ex = smoothstep(0.0, w.x, u.x) * smoothstep(0.0, w.x, 1.0 - u.x);
    let ey = smoothstep(0.0, w.y, u.y) * smoothstep(0.0, w.y, 1.0 - u.y);
    return ex * ey;
}

fn density(u: vec2<f32>, q: vec2<f32>, t: f32, look: f32, progress: f32, centre: f32, width: f32) -> f32 {
    let f = flow(q, t);
    if (look < 0.5) {
        // Band: the centre line rides two slow waves, so it is never a flat stripe.
        let line = centre + 0.07 * sin(6.2832 * u.x * 0.8 + t * 0.19)
            + 0.03 * sin(6.2832 * u.x * 2.1 - t * 0.13);
        let bd = (u.y - line) / width;
        let band = exp(-(bd * bd));
        return band * (0.35 + 0.75 * f) * edge(u, vec2<f32>(0.24, 0.12));
    }
    if (look < 2.5) {
        // Developing and loading: a soft diagonal wave sweeps across over a field that
        // fills in with the steps.
        // Developing blooms out from the middle as the steps go by, like a print coming up.
        let r = length((u - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.0, 0.8));
        let reach = select(0.18 + 0.55 * progress, 0.35, look > 1.5);
        let bloom = 1.0 - smoothstep(reach - 0.25, reach + 0.12, r);
        let base = select(0.08 + 0.5 * bloom, 0.06 + 0.16 * bloom, look > 1.5);
        let s = (u.x + u.y * 0.6) / 1.6;
        let w = fract(t * 0.3) * 1.7 - 0.35;
        let sd = (s - w) / 0.11;
        let sweep = exp(-(sd * sd));
        return (base * (0.2 + 1.1 * f) + 0.5 * sweep) * edge(u, vec2<f32>(0.08, 0.08));
    }
    // Still: a quiet pool in the middle.
    let r = length((u - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.0, 1.25));
    return (1.0 - smoothstep(0.1, 0.62, r)) * (0.4 + 0.6 * f);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let cell = max(rune_param(4u), 2.0);
    let size = max(u_rune.size, vec2<f32>(1.0));
    let pt = in.uv * size;
    let colour = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let look = rune_param(5u);
    if (look > 3.5) {
        // Repeat the mark in points, independent of the window size and DPI.
        let tile = fract(pt / 120.0) * 120.0;
        let p = tile - vec2<f32>(32.0, 40.0);
        let lobes = length(vec2<f32>(abs(p.x) - 2.5, p.y)) - 3.1;
        let tip = max(-p.y, abs(p.x) + p.y - 6.9);
        let heart = min(lobes, tip);
        let q = abs(tile - vec2<f32>(92.0, 94.0));
        let glint = max(q.x, q.y) + 2.0 * min(q.x, q.y) - 4.8;
        let cover = clamp(0.5 - min(heart, glint) * u_rune.scale, 0.0, 1.0);
        let glow = 0.07 * max(0.0, 1.0 - length((pt - vec2<f32>(140.0, 0.0)) / vec2<f32>(740.0, 320.0)));
        return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(colour.rgb), glow + cover * colour.a));
    }
    let ci = floor(pt / cell);
    let centre_pt = (ci + vec2<f32>(0.5)) * cell;
    let dist = length(pt - centre_pt);
    let max_radius = 0.5 * cell * 0.74;
    // Outside a cell's maximum dot radius, cover is 0 regardless of density.
    if ((max_radius - dist) * u_rune.scale + 0.5 <= 0.0) {
        return vec4<f32>(0.0);
    }
    let progress = rune_param(6u);
    let centre = rune_param(7u);
    let u = centre_pt / size;
    // Start a few seconds in, so a still frame already shows the field's shape.
    let t = u_rune.time + 21.5;
    // Small surfaces get a finer flow, so their dots never settle into a flat lattice.
    let grain = select(42.0, 110.0, look < 0.5);
    var d = density(u, (ci * cell) / grain, t, look, progress, centre, max(rune_param(12u), 0.05));
    // A soft clearing keeps text over the field readable.
    let radii = vec2<f32>(rune_param(10u), rune_param(11u));
    if (radii.x > 0.0 && radii.y > 0.0) {
        let k = (centre_pt - vec2<f32>(rune_param(8u), rune_param(9u)) * size) / radii;
        d = d * (1.0 - 0.85 * exp(-dot(k, k)));
    }
    let th = bayer8(vec2<u32>(ci));
    let grow = clamp((d - th) / 0.22, 0.0, 1.0);
    if (grow <= 0.0) {
        return vec4<f32>(0.0);
    }
    let radius = max_radius * sqrt(grow);
    let cover = clamp((radius - dist) * u_rune.scale + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        return vec4<f32>(0.0);
    }
    let a = cover * colour.a * (0.45 + 0.55 * min(d * 1.4, 1.0));
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(colour.rgb), a));
}
"#;

static SPEC: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(WGSL));

/// The dot colour and peak opacity for a look, from the theme.
fn ink(t: &StudioTheme, look: Look) -> Color {
    match (look, t.dark) {
        (Look::Canvas, _) => t.p.accent.alpha(0.04),
        (Look::Still, true) => t.p.muted.alpha(0.30),
        (Look::Still, false) => t.p.muted.alpha(0.28),
        (_, true) => t.p.accent_text.alpha(0.38),
        (_, false) => t.p.accent.alpha(0.34),
    }
}

/// A soft clearing in the field: centre as fractions of the element, radii in points.
type Clearing = Option<([f32; 2], [f32; 2])>;

fn layer_with(t: &StudioTheme, look: Look, animate: bool, centre: f32, clearing: Clearing, width: f32) -> El {
    let ([cx, cy], [rx, ry]) = clearing.unwrap_or_default();
    let shader = ElementShader::new(&*SPEC)
        .uniform_color(ink(t, look))
        .uniform_f32(CELL)
        .uniform_f32(look.id())
        .uniform_f32(look.progress())
        .uniform_f32(centre)
        .uniform_vec4([cx, cy, rx, ry])
        .uniform_f32(width)
        .clock(animate && !matches!(look, Look::Still | Look::Pool));
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        // The shader draws over the element's own layer, which needs something in it.
        .fill(Color::TRANSPARENT.alpha(0.002))
        .shader(shader)
}

/// Decorative, never animated. Leave the inspection and fullscreen viewers plain.
pub fn canvas(t: &StudioTheme) -> El {
    layer_with(t, Look::Canvas, false, 0.0, None, 0.0)
}

/// The band behind the first screen, full width and `HEIGHT` tall, with a clearing where
/// the question sits.
pub fn field(s: &StudioApp, t: &StudioTheme) -> El {
    el().key("dither-field")
        .w_full()
        .h(HEIGHT)
        .a11y_hidden()
        .child(layer_with(
            t,
            Look::Band,
            s.background_animations_active(),
            0.56,
            Some(([0.5, 0.41], [300.0, 125.0])),
            0.2,
        ))
}

/// A dither layer for a media well with a message in its middle, kept clear of the text.
pub fn well(t: &StudioTheme, look: Look, animate: bool) -> El {
    layer_with(t, look, animate, 0.5, Some(([0.5, 0.5], [190.0, 70.0])), 0.2)
}

/// The mark of an empty page: a still accent pool with the icon in its clear middle.
pub fn empty_mark(t: &StudioTheme, glyph: &'static rune::Icon) -> El {
    el().size(160.0, 112.0)
        .center()
        .child(layer_with(t, Look::Pool, false, 0.5, Some(([0.5, 0.5], [26.0, 24.0])), 0.2))
        .child(rune::icon(glyph, 48.0).color(t.p.accent))
}

/// The same for a tile in the feed, with a one line label in its middle.
pub fn tile(t: &StudioTheme, look: Look, animate: bool) -> El {
    layer_with(t, look, animate, 0.5, Some(([0.5, 0.5], [84.0, 22.0])), 0.2)
}

/// The band across a banner card, kept clear of the text on its leading side. It drifts
/// while `live` and stands still otherwise.
pub fn banner(s: &StudioApp, t: &StudioTheme, live: bool) -> El {
    layer_with(
        t,
        if live { Look::Band } else { Look::Still },
        live && s.background_animations_active(),
        0.55,
        Some(([0.0, 0.5], [420.0, 90.0])),
        0.42,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_is_valid_wgsl() {
        let full = format!("{}\n{}", rune::ELEMENT_SHADER_PRELUDE_WGSL, WGSL);
        let module = naga::front::wgsl::parse_str(&full).expect("parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("validates");
    }

    #[test]
    fn the_shader_never_raises_a_possibly_negative_base_to_a_power() {
        // WGSL leaves pow(x, y) undefined for x < 0; squares are written as x * x.
        assert!(!WGSL.contains("pow("), "use x * x instead of pow");
    }

    #[test]
    fn looks_carry_their_progress() {
        assert_eq!(Look::Developing(1.4).progress(), 1.0);
        assert_eq!(Look::Band.progress(), 0.0);
        let ids = [Look::Band, Look::Developing(0.0), Look::Loading, Look::Still].map(Look::id);
        assert_eq!(ids, [0.0, 1.0, 2.0, 3.0]);
    }
}
