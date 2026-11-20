//! Pixel Voyage scene art helpers shared across Studio, Viewer, Sidebar and Server.
//!
//! Includes the sparse pixel starfield (with stepped twinkle when motion is allowed),
//! the harbour empty-state banner with `brand::boat` scaled ×4, the sidebar sea strip,
//! and the stepped pixel-block progress bar.

use crate::brand::{self, Rgb};
use crate::theme::StudioTheme;
use rune::{Color, El, Shape, el, row};

/// One pixel of scenery in points (3 pt = 6 device px at 2×).
#[allow(dead_code)]
pub const CELL: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Rgb,
}

#[inline]
pub fn rgb_bytes([red, green, blue]: Rgb) -> Color {
    let linear = |byte: u8| rune::color::srgb_decode(f32::from(byte) / 255.0);
    Color {
        r: linear(red),
        g: linear(green),
        b: linear(blue),
        a: 1.0,
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

struct Lcg(u32);

impl Lcg {
    fn next(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.0 >> 8) as usize) % bound.max(1)
    }
}

struct Grid {
    cols: usize,
    rows: usize,
    cell: f32,
    cells: Vec<Option<Rgb>>,
}

impl Grid {
    fn new(width: f32, height: f32, cell: f32) -> Self {
        let cols = (width / cell).ceil().max(1.0) as usize;
        let rows = (height / cell).round().max(1.0) as usize;
        Self {
            cols,
            rows,
            cell,
            cells: vec![None; cols * rows],
        }
    }

    fn put(&mut self, x: i32, y: i32, color: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.cols && (y as usize) < self.rows {
            self.cells[y as usize * self.cols + x as usize] = Some(color);
        }
    }

    fn fill_rows(&mut self, from: usize, to: usize, color: Rgb) {
        for y in from..to.min(self.rows) {
            for x in 0..self.cols {
                self.cells[y * self.cols + x] = Some(color);
            }
        }
    }

    fn rects(&self, width: f32) -> Vec<SceneRect> {
        let mut out = Vec::new();
        for y in 0..self.rows {
            let mut x = 0;
            while x < self.cols {
                let Some(color) = self.cells[y * self.cols + x] else {
                    x += 1;
                    continue;
                };
                let start = x;
                while x < self.cols && self.cells[y * self.cols + x] == Some(color) {
                    x += 1;
                }
                let left = start as f32 * self.cell;
                out.push(SceneRect {
                    x: left,
                    y: y as f32 * self.cell,
                    w: if x == self.cols {
                        (width - left).max(0.0)
                    } else {
                        (x - start) as f32 * self.cell
                    },
                    h: self.cell,
                    color,
                });
            }
        }
        out
    }
}

pub fn scenery_shape(rects: &[SceneRect]) -> Shape {
    rects.iter().fold(Shape::new(), |shape, r| {
        shape.fill(
            vec![
                [r.x, r.y],
                [r.x + r.w, r.y],
                [r.x + r.w, r.y + r.h],
                [r.x, r.y + r.h],
            ],
            rgb_bytes(r.color),
        )
    })
}

struct ScenePalette {
    sky_top: Rgb,
    sky_bottom: Rgb,
    crest: Rgb,
    water: Rgb,
    deep: Rgb,
    star: Rgb,
    star_alt: Rgb,
}

const NIGHT_STEPS: [Rgb; 4] = [
    [0x2d, 0x3c, 0x5f],
    [0x26, 0x32, 0x4d],
    [0x1d, 0x28, 0x40],
    [0x12, 0x1a, 0x2b],
];

const NIGHT: ScenePalette = ScenePalette {
    sky_top: [0x26, 0x32, 0x4d],
    sky_bottom: [0x12, 0x1a, 0x2b],
    crest: [0x8c, 0xc0, 0xd8],
    water: [0x2e, 0x54, 0x88],
    deep: [0x20, 0x3d, 0x68],
    star: [0xf4, 0xef, 0xe3],
    star_alt: [0xd3, 0xba, 0x6b],
};

const DAY: ScenePalette = ScenePalette {
    sky_top: [0x7f, 0xbf, 0xe0],
    sky_bottom: [0xb9, 0xe0, 0xee],
    crest: [0xd6, 0xf1, 0xea],
    water: [0x3f, 0x9a, 0x8c],
    deep: [0x2b, 0x7a, 0x6e],
    star: [0xff, 0xfd, 0xf7],
    star_alt: [0xdf, 0xee, 0xf3],
};

fn paint_sea(grid: &mut Grid, top: usize, palette: &ScenePalette) {
    for y in top..grid.rows {
        let band = y - top;
        let color = match band {
            0..=2 => palette.water,
            _ => palette.deep,
        };
        grid.fill_rows(y, y + 1, color);
    }
    let mut random = Lcg(0xc2e5);
    let mut x = random.next(5) as i32;
    while x < grid.cols as i32 {
        let run = 1 + random.next(2) as i32;
        for dx in 0..run {
            grid.put(x + dx, top as i32, palette.crest);
        }
        x += run + 3 + random.next(5) as i32;
    }
}

/// Sea strip for the foot of the sidebar or banners (3 px grid).
#[allow(dead_code)]
pub fn sea_strip(width: f32, height: f32, night: bool) -> El {
    rune::memo(
        "sea-strip",
        (width.to_bits(), height.to_bits(), night),
        move || {
            let palette = if night { &NIGHT } else { &DAY };
            let mut grid = Grid::new(width, height, CELL);
            paint_sea(&mut grid, 0, palette);
            let shape = scenery_shape(&grid.rects(width));
            el().w(width)
                .h(height)
                .clip_rounded(0.0)
                .shape(shape)
                .a11y_hidden()
        },
    )
}

/// Harbour banner with sky gradient bands, stars/moon (or sun/clouds), sea strip, and
/// `brand::boat` scaled ×4 on the waterline inside a pixel-framed box.
pub fn harbour_banner(width: f32, height: f32, t: &StudioTheme) -> El {
    let night = t.dark;
    let frame_color = t.p.frame;
    let shadow = t.hard_shadow();
    let inner = rune::memo(
        "harbour-banner",
        (width.to_bits(), height.to_bits(), night),
        move || {
            const BANNER_CELL: f32 = 4.0;
            const SEA_ROWS: usize = 7;
            let palette = if night { &NIGHT } else { &DAY };
            let mut grid = Grid::new(width, height, BANNER_CELL);
            let waterline = grid.rows.saturating_sub(SEA_ROWS);

            let steps = NIGHT_STEPS.len();
            for (step, night_color) in NIGHT_STEPS.iter().enumerate() {
                let from = waterline * step / steps;
                let to = waterline * (step + 1) / steps;
                let frac = step as f32 / (steps - 1) as f32;
                let color = if night {
                    *night_color
                } else {
                    mix(palette.sky_top, palette.sky_bottom, frac)
                };
                grid.fill_rows(from, to, color);
            }

            let cols = grid.cols as i32;
            let mut random = Lcg(0x5eed);
            if night {
                let count = (grid.cols / 8).max(6);
                for i in 0..count {
                    let x = random.next(grid.cols) as i32;
                    let y = 2 + random.next((waterline * 2 / 3).saturating_sub(2).max(1)) as i32;
                    grid.put(
                        x,
                        y,
                        if i % 4 == 0 {
                            palette.star_alt
                        } else {
                            palette.star
                        },
                    );
                }
                const MOON: [&str; 5] = [".XX..", "XX...", "XX...", "XXX..", ".XXX."];
                let (mx, my) = (cols * 4 / 5, 3);
                for (row_idx, line) in MOON.iter().enumerate() {
                    for (col_idx, ch) in line.bytes().enumerate() {
                        if ch == b'X' {
                            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                                grid.put(
                                    mx + col_idx as i32 * 2 + dx,
                                    my + row_idx as i32 * 2 + dy,
                                    palette.star,
                                );
                            }
                        }
                    }
                }
            } else {
                let (sx, sy) = (cols * 4 / 5, 5);
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        if dx.abs() == 2 && dy.abs() == 2 {
                            continue;
                        }
                        let core = dx.abs() <= 1 && dy.abs() <= 1;
                        grid.put(
                            sx + dx,
                            sy + dy,
                            if core {
                                [0xfb, 0xe9, 0xa6]
                            } else {
                                [0xf6, 0xc8, 0x5a]
                            },
                        );
                    }
                }
                for (cx, cy) in [(cols / 6, 4), (cols * 5 / 9, 6)] {
                    for dx in 1..=4 {
                        grid.put(cx + dx, cy, [0xff, 0xff, 0xff]);
                    }
                    for dx in 0..=6 {
                        grid.put(cx + dx, cy + 1, [0xff, 0xff, 0xff]);
                    }
                    for dx in 1..=5 {
                        grid.put(cx + dx, cy + 2, [0xdf, 0xee, 0xf3]);
                    }
                }
            }

            paint_sea(&mut grid, waterline, palette);

            // Paint brand::boat at 4 px per cell (scaled ×4) with its keel resting on the waterline.
            let boat_center = cols / 3;
            let boat_rise = waterline as i32 - 25;
            brand::boat(night, |x, y, color| {
                grid.put(x as i32 - 16 + boat_center, y as i32 + boat_rise, color);
            });

            // A small distant sail on the right horizon.
            let sail_mast = cols * 3 / 4;
            let haze = mix(palette.sky_bottom, palette.sky_top, 0.25);
            brand::distant_sail(night, |x, y, color| {
                grid.put(
                    sail_mast - 2 + x as i32,
                    waterline as i32 - 7 + y as i32,
                    mix(color, haze, 0.25),
                );
            });

            el().size(width, height)
                .radius(6.0)
                .clip_rounded(6.0)
                .shape(scenery_shape(&grid.rects(width)))
        },
    );

    el().key("harbour-banner")
        .w(width)
        .h(height)
        .radius(6.0)
        .box_shadow(shadow)
        .child(inner)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(6.0)
                .border(2.0, frame_color)
                .a11y_hidden(),
        )
        .a11y_hidden()
}

/// Sparse pixel starfield background layer (3 px squares in `faint`, `frame`, and one `brass`).
/// Twinkles with stepped opacity when `!reduced_motion`. Day theme renders a soft `sky_bottom`
/// wash with no stars.
pub fn starfield(t: &StudioTheme, reduced_motion: bool, now: f64) -> El {
    let mut layer = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(0.0)
        .a11y_hidden();

    if !t.dark {
        // Day has no stars and no tint, so the page matches the rail and title strip.
        return layer;
    }

    // Deterministic sparse constellation across a 1440×900 stage.
    const STARS: [(f32, f32, u8, Option<f64>); 26] = [
        (48.0, 36.0, 0, Some(0.0)),
        (142.0, 72.0, 1, None),
        (238.0, 44.0, 0, None),
        (316.0, 128.0, 1, Some(1.1)),
        (420.0, 58.0, 0, None),
        (518.0, 102.0, 2, Some(2.3)), // brass star
        (640.0, 40.0, 1, None),
        (748.0, 92.0, 0, None),
        (856.0, 54.0, 1, Some(0.7)),
        (964.0, 118.0, 0, None),
        (1068.0, 48.0, 1, None),
        (1140.0, 134.0, 0, Some(1.9)),
        (92.0, 210.0, 1, None),
        (196.0, 290.0, 0, None),
        (84.0, 420.0, 1, Some(2.8)),
        (170.0, 540.0, 0, None),
        (68.0, 660.0, 1, None),
        (1020.0, 230.0, 0, None),
        (1110.0, 340.0, 1, Some(0.4)),
        (980.0, 460.0, 0, None),
        (1090.0, 570.0, 1, None),
        (340.0, 620.0, 0, None),
        (560.0, 670.0, 1, None),
        (780.0, 640.0, 0, Some(1.5)),
        (920.0, 680.0, 1, None),
        (460.0, 190.0, 0, None),
    ];

    for (x, y, kind, twinkle_phase) in STARS {
        let base_color = match kind {
            2 => t.p.brass,
            1 => t.p.frame,
            _ => t.p.faint,
        };
        let alpha = if let Some(phase) = twinkle_phase
            && !reduced_motion
        {
            match ((now * 1.8 + phase).floor() as i64).rem_euclid(4) {
                0 => 1.0,
                1 => 0.55,
                2 => 0.30,
                _ => 0.70,
            }
        } else if kind == 2 {
            0.9
        } else {
            0.65
        };
        layer = layer.child(
            el().pin(Some(x), Some(y), None, None)
                .size(3.0, 3.0)
                .fill(base_color.alpha(alpha)),
        );
    }

    layer
}

/// Stepped pixel-block progress bar (used for 24-block stage/viewer bars and 8-block top bar).
pub fn pixel_progress_bar(
    blocks: usize,
    frac: f32,
    block_w: f32,
    block_h: f32,
    gap: f32,
    filled_color: Color,
    empty_color: Color,
) -> El {
    let filled = ((frac.clamp(0.0, 1.0) * blocks as f32).round() as usize).min(blocks);
    let mut r = row().gap(gap).center_y();
    for i in 0..blocks {
        r = r.child(
            el().size(block_w, block_h)
                .radius(1.0)
                .fill(if i < filled { filled_color } else { empty_color }),
        );
    }
    r
}
