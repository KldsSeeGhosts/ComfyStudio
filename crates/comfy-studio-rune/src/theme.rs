use rune::color::hex;
use rune::{Color, El, Shadow, TextStyle};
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

pub const FONT_FAMILY: &str = "Inter";
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/Newsreader-Variable.ttf"),
];

/// The band the window's own controls sit in: 52 points on a Mac, where it is the toolbar
/// beside the sidebar and the traffic lights sit in its middle, 44 elsewhere.
pub fn titlebar_height() -> f32 {
    if crate::platform::mac() { 52.0 } else { 44.0 }
}

pub struct Type;
impl Type {
    pub const HERO: TextStyle = Self::display(36.0, 46.0);
    pub const TITLE: TextStyle = Self::display(24.0, 30.0);
    pub const LOGO: TextStyle = Self::display(23.0, 30.0).tracking(-1.0);
    pub const HEADING: TextStyle = TextStyle::new(16.0, 650.0).lh(22.0);
    pub const PROMPT: TextStyle = TextStyle::new(16.0, 420.0).lh(24.0);
    pub const BODY: TextStyle = TextStyle::new(14.0, 440.0).lh(21.0);
    pub const LABEL: TextStyle = TextStyle::new(13.0, 560.0).lh(18.0);
    pub const SMALL: TextStyle = TextStyle::new(12.0, 470.0).lh(16.0);
    pub const SECTION: TextStyle = TextStyle::new(12.0, 650.0).lh(16.0).tracking(0.10);

    const fn display(size: f32, height: f32) -> TextStyle {
        TextStyle::new(size, 620.0)
            .family(rune::Family::Named("Newsreader"))
            .lh(height)
            .tracking(-0.4)
    }

    pub const NUM: TextStyle = TextStyle::new(12.0, 500.0)
        .lh(16.0)
        .tracking(0.0)
        .features("'tnum' 1");
    pub const NUM_SM: TextStyle = TextStyle::new(11.0, 500.0)
        .lh(14.0)
        .tracking(0.0)
        .features("'tnum' 1");
    pub const NUM_LG: TextStyle = TextStyle::new(13.0, 500.0)
        .lh(18.0)
        .tracking(0.0)
        .features("'tnum' 1");
}
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub glass_hover_ink: Color,
    pub paper: Color,
    pub lilac: Color,
    pub satin: Color,
    pub grid: Color,
    pub canvas: Color,
    pub chrome: Color,
    pub raised: Color,
    pub floating: Color,
    pub well: Color,
    pub ink: Color,
    pub muted: Color,
    pub faint: Color,
    pub line: Color,
    pub line_strong: Color,
    pub hover: Color,
    pub press: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_press: Color,
    pub accent_text: Color,
    pub accent_bg: Color,
    pub on_accent: Color,
    pub live: Color,
    pub ok: Color,
    pub warn: Color,
    pub favorite: Color,
    pub danger: Color,
    pub danger_bg: Color,
    pub tint_vary: Color,
    pub tint_edit: Color,
    pub tint_upscale: Color,
    pub tint_animate: Color,
    pub shadow: Color,
    pub glass: Color,
    pub glass_ink: Color,
    pub glass_muted: Color,
    pub glass_hover: Color,
    pub media_favorite: Color,
    pub media_progress: Color,
    pub scrim_bottom: Color,
}
fn h(s: &str) -> Color {
    hex(s).unwrap()
}
impl Palette {
    pub fn dark() -> Self {
        Self {
            glass_hover_ink: h("#211525"),
            paper: h("#302332"),
            lilac: h("#403451"),
            satin: h("#a25c82"),
            grid: h("#c8bcdd10"),
            canvas: h("#1b1726"),
            chrome: h("#211d2e"),
            raised: h("#2a2438"),
            floating: h("#362d46"),
            well: h("#171320"),
            ink: h("#faf7ff"),
            muted: h("#c9c2d6"),
            faint: h("#aaa3bb"),
            line: h("#463950"),
            line_strong: h("#655776"),
            hover: h("#ffe0f512"),
            press: h("#ffb3cf24"),
            accent: h("#f593b7"),
            accent_hover: h("#ffb4d0"),
            accent_press: h("#dc709c"),
            accent_text: h("#ffb4d0"),
            accent_bg: h("#f593b724"),
            on_accent: h("#210c1b"),
            live: h("#69d4ff"),
            ok: h("#4de4ac"),
            warn: h("#ffbc46"),
            favorite: h("#f593b7"),
            danger: h("#ff718b"),
            danger_bg: h("#411e2b"),
            tint_vary: h("#69d4ff"),
            tint_edit: h("#c5a4ff"),
            tint_upscale: h("#4de4ac"),
            tint_animate: h("#ff9cc4"),
            shadow: h("#000000"),
            glass: h("#100b19bf"),
            glass_ink: h("#ffffff"),
            glass_muted: h("#eee6f8"),
            glass_hover: h("#ffffff"),
            media_favorite: h("#ffb4d0"),
            media_progress: h("#ffffff"),
            scrim_bottom: h("#100b19c9"),
        }
    }
    pub fn light() -> Self {
        Self {
            glass_hover_ink: h("#211525"),
            paper: h("#fff6f9"),
            lilac: h("#f3ecff"),
            satin: h("#f9bdd1"),
            grid: h("#c8bcdd3b"),
            canvas: h("#f7f4fb"),
            chrome: h("#fffcff"),
            raised: h("#ffffff"),
            floating: h("#ffffff"),
            well: h("#f0ecf9"),
            ink: h("#433b58"),
            muted: h("#6d5680"),
            faint: h("#736a89"),
            line: h("#e9deef"),
            line_strong: h("#d9cbe4"),
            hover: h("#6e23500d"),
            press: h("#6e23501c"),
            accent: h("#b5386a"),
            accent_hover: h("#c74478"),
            accent_press: h("#9e2659"),
            accent_text: h("#b53266"),
            accent_bg: h("#ffe5efff"),
            on_accent: h("#ffffff"),
            live: h("#12688b"),
            ok: h("#176b42"),
            warn: h("#7a4f00"),
            favorite: h("#b5386a"),
            danger: h("#b42437"),
            danger_bg: h("#ffebee"),
            tint_vary: h("#175f9e"),
            tint_edit: h("#5e3bb5"),
            tint_upscale: h("#0b6b5e"),
            tint_animate: h("#a62a5c"),
            shadow: h("#000000"),
            glass: h("#100b19bf"),
            glass_ink: h("#ffffff"),
            glass_muted: h("#eee6f8"),
            glass_hover: h("#ffffff"),
            media_favorite: h("#ffb4d0"),
            media_progress: h("#ffffff"),
            scrim_bottom: h("#100b19c9"),
        }
    }
}
pub struct StudioTheme {
    pub kit: Kit,
    pub dark: bool,
    pub p: Palette,
}
impl StudioTheme {
    pub fn tint(&self, a: comfy_core::types::ActionKind) -> (Color, Color) {
        use comfy_core::types::ActionKind::*;
        let fg = match a {
            Create => return (self.p.muted, self.p.hover),
            Vary => self.p.tint_vary,
            Edit => self.p.tint_edit,
            Upscale => self.p.tint_upscale,
            Animate => self.p.tint_animate,
        };
        (fg, fg.alpha(if self.dark { 0.16 } else { 0.10 }))
    }
    pub fn small_shadow(&self) -> Shadow {
        Shadow {
            y: 1.,
            blur: 2.,
            color: self.p.shadow.alpha(if self.dark { 0.40 } else { 0.08 }),
            ..self.soft_shadow()
        }
    }
    pub fn large_shadow(&self) -> Shadow {
        Shadow {
            y: 16.,
            blur: 48.,
            color: self.p.shadow.alpha(if self.dark { 0.55 } else { 0.16 }),
            ..self.soft_shadow()
        }
    }
    pub fn build(dark: bool) -> Self {
        let p = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };

        let mut kit = Kit::from_palette(PaletteSeed {
            bg: p.canvas,
            fg: p.ink,
            accent: p.accent,
        });
        kit.c.border_focus = p.accent_text;
        kit.radius.sm = Self::R_SM;
        kit.radius.md = Self::R_MD;
        kit.radius.lg = 16.0;

        Self { kit, dark, p }
    }

    pub fn wire_color(&self, dtype: &str) -> Color {
        let p = &self.p;
        match dtype {
            "MODEL" => p.tint_edit,
            "CLIP" => p.warn,
            "VAE" => p.danger,
            "CONDITIONING" => p.accent_text,
            "LATENT" => p.tint_animate,
            "IMAGE" => p.ok,
            "VIDEO" | "MASK" => p.tint_upscale,
            _ => p.muted,
        }
    }

    /// Corner radii for the soft surfaces: controls, cards and tiles, floating panels.
    pub const R_SM: f32 = 8.0;
    pub const R_MD: f32 = 12.0;
    /// The composer and other large floating surfaces.
    #[allow(dead_code)]
    pub const R_LG: f32 = 16.0;

    /// The blurred shadow under anything that floats over the canvas: the composer,
    /// popovers, drawers, dialogs.
    pub fn soft_shadow(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: self.p.shadow.alpha(if self.dark { 0.50 } else { 0.12 }),
            inset: false,
        }
    }

    /// The edge of a surface without a hairline. Dark: a faint lit top edge drawn inside
    /// the surface. Light: a tight ambient shadow under white panels.
    pub fn edge(&self, el: El) -> El {
        if self.dark {
            el.box_shadow(Shadow {
                x: 0.0,
                y: 1.0,
                blur: 0.0,
                spread: 0.0,
                color: self.p.ink.alpha(0.06),
                inset: true,
            })
        } else {
            el.box_shadow(Shadow {
                x: 0.0,
                y: 1.0,
                blur: 3.0,
                spread: 0.0,
                color: self.p.shadow.alpha(0.07),
                inset: false,
            })
        }
    }

    /// A floating surface: `floating` fill, the lit edge and the soft shadow, no hairline.
    /// The caller sets the radius (`R_MD` for popovers, `R_LG` for the composer).
    pub fn floating(&self, el: El) -> El {
        // Popovers grow out of what opened them and fade, rather than blink in.
        self.edge(el.fill(self.p.floating))
            .box_shadow(self.soft_shadow())
            .transition(
                rune::Transition::scale(0.96)
                    .combined(rune::Transition::offset(0.0, 4.0))
                    .combined(rune::Transition::opacity()),
            )
    }

    /// A quiet edge for things that only inform (a keycap, a count, a status chip).
    pub fn outlined(&self, el: El) -> El {
        self.edge(el)
    }
}
