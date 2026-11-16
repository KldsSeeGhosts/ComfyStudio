use rune::color::hex;
use rune::{Color, oklch};
use rune_kit::{Kit, PaletteSeed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceMode {
    System,
    Dark,
    Light,
}

impl AppearanceMode {
    pub fn resolve(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Dark => true,
            Self::Light => false,
        }
    }
}

pub struct StudioTheme {
    pub kit: Kit,
    pub dark: bool,
    pub well: Color,
    pub well_border: Color,
    pub live: Color,
    pub live_wash: Color,
    pub ok: Color,
    pub warn: Color,
    pub fault: Color,
    pub canvas_bg: Color,
    pub canvas_grid: Color,
    pub node_bg: Color,
    pub node_header: Color,
}

impl StudioTheme {
    pub fn build(dark: bool) -> Self {
        let (bg, fg, accent, live) = if dark {
            (
                hex("#161618").unwrap(),
                hex("#efeff1").unwrap(),
                hex("#e4e4e8").unwrap(),
                oklch(0.66, 0.145, 42.0),
            )
        } else {
            (
                hex("#fafafa").unwrap(),
                hex("#18181a").unwrap(),
                hex("#222226").unwrap(),
                oklch(0.57, 0.15, 41.0),
            )
        };

        let mut kit = Kit::from_palette(PaletteSeed { bg, fg, accent });
        kit.c.border_focus = if dark {
            hex("#dcdce2b4").unwrap()
        } else {
            hex("#28282eaa").unwrap()
        };
        kit.radius.sm = 5.0;
        kit.radius.md = 8.0;
        kit.radius.lg = 12.0;

        let (well, well_border, canvas_bg, canvas_grid, node_bg, node_header) = if dark {
            (
                hex("#0f0f10").unwrap(),
                hex("#ffffff14").unwrap(),
                hex("#0e0e10").unwrap(),
                hex("#ffffff0e").unwrap(),
                hex("#1c1c1f").unwrap(),
                hex("#232327").unwrap(),
            )
        } else {
            (
                hex("#eeeef0").unwrap(),
                hex("#00000016").unwrap(),
                hex("#f2f2f5").unwrap(),
                hex("#0000000e").unwrap(),
                hex("#ffffff").unwrap(),
                hex("#f5f5f7").unwrap(),
            )
        };

        Self {
            kit,
            dark,
            well,
            well_border,
            live,
            live_wash: live.alpha(if dark { 0.18 } else { 0.13 }),
            ok: oklch(if dark { 0.72 } else { 0.56 }, 0.14, 148.0),
            warn: oklch(if dark { 0.76 } else { 0.60 }, 0.14, 78.0),
            fault: oklch(if dark { 0.66 } else { 0.54 }, 0.18, 26.0),
            canvas_bg,
            canvas_grid,
            node_bg,
            node_header,
        }
    }

    pub fn wire_color(&self, dtype: &str) -> Color {
        let l = if self.dark { 0.72 } else { 0.52 };
        match dtype {
            "MODEL" => oklch(l, 0.13, 285.0),
            "CLIP" => oklch(l, 0.14, 85.0),
            "VAE" => oklch(l, 0.15, 25.0),
            "CONDITIONING" => oklch(l, 0.15, 52.0),
            "LATENT" => oklch(l, 0.14, 330.0),
            "IMAGE" => oklch(l, 0.13, 235.0),
            _ => self.kit.c.text_muted,
        }
    }
}
