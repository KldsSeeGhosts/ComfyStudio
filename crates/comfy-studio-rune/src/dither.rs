//! The dither field behind the first screen: dots of the accent colour on a Bayer
//! grid, densest in a soft band that swells and thins in waves. It drifts slowly
//! sideways, so the empty canvas reads as a lit, living surface rather than a flat glow.

use crate::state::StudioApp;
use crate::theme::StudioTheme;
use rune::{Color, El, LoopSpec, SurfaceFit, el, row};
use std::cell::RefCell;

/// 8×8 ordered-dither thresholds, 0 to 63.
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Size of the field in points, and of one dot cell.
pub const WIDTH: f32 = 1200.0;
pub const HEIGHT: f32 = 440.0;
const CELL: f32 = 6.0;
/// Pixels per point in the texture, so the dots stay crisp on high density screens.
const SCALE: u32 = 2;

fn srgb8(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

/// Straight-alpha RGBA for one tile of the field. The density only uses whole waves
/// across x, so tiles laid side by side join without a seam. `phase` (0 to 1) shifts
/// the waves, so two tiles with different phases shimmer against each other.
pub fn field_rgba(color: Color, max_alpha: f32, phase: f32) -> (u32, u32, Vec<u8>) {
    let cols = (WIDTH / CELL) as u32;
    let rows = (HEIGHT / CELL) as u32;
    let cell_px = CELL as u32 * SCALE;
    let (w, h) = (cols * cell_px, rows * cell_px);
    let mut out = vec![0u8; (w * h * 4) as usize];
    let rgb = [srgb8(color.r), srgb8(color.g), srgb8(color.b)];
    let tau = std::f32::consts::TAU;
    // A dot fills its cell less a one-pixel-per-point gutter, so the grid reads as dots.
    let dot = cell_px - SCALE;
    for cy in 0..rows {
        let v = (cy as f32 + 0.5) / rows as f32;
        for cx in 0..cols {
            let u = (cx as f32 + 0.5) / cols as f32;
            // The band's centre line rides a slow wave, so it is never a flat stripe.
            let centre = 0.5 + 0.12 * (tau * (u + phase)).sin() + 0.05 * (tau * (3.0 * u - phase)).sin();
            let band = (-((v - centre) / 0.2).powi(2)).exp();
            let ripple = 0.5 + 0.5 * (tau * (2.0 * u + phase) + 5.0 * v).sin();
            let density = band * (0.45 + 0.55 * ripple);
            let threshold = BAYER[(cy % 8) as usize][(cx % 8) as usize] as f32 / 64.0;
            if density <= threshold + 0.04 {
                continue;
            }
            let a = (max_alpha * (0.35 + 0.65 * band) * 255.0).round() as u8;
            let x0 = cx * cell_px;
            let y0 = cy * cell_px;
            for y in y0..y0 + dot {
                let start = ((y * w + x0) * 4) as usize;
                for px in out[start..start + dot as usize * 4].chunks_exact_mut(4) {
                    px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
                }
            }
        }
    }
    (w, h, out)
}

thread_local! {
    /// The two tiles for the current accent, built once per colour.
    static TILES: RefCell<Option<([u32; 4], [rune::Image; 2])>> = const { RefCell::new(None) };
}

/// The animated field across the full width: two tiles at different phases, one
/// drifting left and one right, each breathing on its own beat. Reduced motion shows
/// it still.
pub fn field(s: &StudioApp, t: &StudioTheme) -> El {
    let Some(cache) = s.image_cache.as_ref() else {
        return el();
    };
    let accent = t.p.accent;
    let max_alpha = if t.dark { 0.22 } else { 0.16 };
    let key = [accent.r, accent.g, accent.b, max_alpha].map(f32::to_bits);
    let tiles = TILES.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some((k, tiles)) = slot.as_ref()
            && *k == key
        {
            return tiles.clone();
        }
        let make = |phase| {
            let (w, h, bytes) = field_rgba(accent, max_alpha, phase);
            cache.rgba(w, h, bytes)
        };
        let tiles = [make(0.0), make(0.37)];
        *slot = Some((key, tiles.clone()));
        tiles
    });
    let still = s.reduced_motion.get();
    let layer = |image: &rune::Image, period: f64, leftward: bool, breathe: f64| {
        // Three copies side by side cover any window; sliding by one copy loops
        // without a jump.
        let mut strip = row().absolute(0.0, 0.0).size(WIDTH * 3.0, HEIGHT);
        for _ in 0..3 {
            strip = strip.child(el().size(WIDTH, HEIGHT).pixels_fit(image.pixels(), SurfaceFit::Fill));
        }
        let layer = el().absolute(0.0, 0.0).w_full().h(HEIGHT).clip_fade(160.0, 0.0, 160.0, 0.0);
        if still {
            return layer.child(strip.opacity(0.75));
        }
        let third = 1.0 / 3.0;
        let (from, to) = if leftward { ([0.0, 0.0], [-third, 0.0]) } else { ([-third, 0.0], [0.0, 0.0]) };
        layer
            .child(strip.looping(LoopSpec::slide(period, from, to).easing(rune::Easing::LINEAR)))
            .looping(LoopSpec::opacity(breathe, 0.0, 0.45, 1.0))
    };
    el().key("dither-field")
        .w_full()
        .h(HEIGHT)
        .a11y_hidden()
        .child(layer(&tiles[0], 90.0, true, 7.0))
        .child(layer(&tiles[1], 130.0, false, 11.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_tiles_without_a_seam() {
        let (w, h, px) = field_rgba(Color { r: 0.3, g: 0.4, b: 1.0, a: 1.0 }, 0.3, 0.2);
        assert_eq!(px.len(), (w * h * 4) as usize);
        let lit = px.chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(lit > 0 && lit < (w * h) as usize / 2, "some dots, mostly empty");
        // The first and last eight columns of dots hold about as many dots, so copies
        // laid side by side join without a visible edge.
        let cell = CELL as u32 * SCALE;
        let dots = |from: u32| -> i64 {
            (from..from + 8)
                .map(|c| (0..h).step_by(cell as usize).filter(|y| px[((y * w + c * cell) * 4 + 3) as usize] > 0).count() as i64)
                .sum()
        };
        let cols = w / cell;
        let (first, last) = (dots(0), dots(cols - 8));
        assert!((first - last).abs() * 5 <= first.max(last), "{first} vs {last}");
    }
}
