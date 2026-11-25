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

pub const SANS_FAMILY: &str = "Inter Variable";
/// The sans slot: San Francisco on macOS, as every Mac app draws its interface, with Inter
/// behind it; Inter everywhere else.
pub const SANS_FAMILIES: &str = if cfg!(target_os = "macos") { "System Font, Inter Variable" } else { SANS_FAMILY };
/// The mono slot: SF Mono on macOS, Cascadia Mono or Consolas on Windows.
pub const MONO_FAMILIES: &str = if cfg!(target_os = "macos") { "ui-monospace, Menlo" } else { "Cascadia Mono, Consolas" };
pub const FONTS: &[&[u8]] = &[include_bytes!("../assets/fonts/InterVariable.ttf")];

/// The band the window's own controls sit in: 52 points on a Mac, where it is the toolbar
/// beside the sidebar and the traffic lights sit in its middle, 44 elsewhere.
pub fn titlebar_height() -> f32 {
    if crate::platform::mac() { 52.0 } else { 44.0 }
}

/// Letter spacing tuned for Inter. San Francisco tracks itself by size, so on macOS it
/// takes none.
const fn tr(points: f32) -> f32 {
    if cfg!(target_os = "macos") { 0.0 } else { points }
}

pub struct Type;
impl Type {
    pub const TITLE: TextStyle = TextStyle::new(22.0, 600.0).lh(28.0).tracking(tr(-0.30));
    pub const HEADING: TextStyle = TextStyle::new(15.0, 600.0).lh(22.0).tracking(tr(-0.10));
    pub const PROMPT: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).tracking(tr(-0.12));
    pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0).tracking(tr(-0.10));
    pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0).tracking(tr(-0.08));
    pub const SMALL: TextStyle = TextStyle::new(12.0, 450.0).lh(16.0).tracking(0.0);
    pub const SECTION: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).tracking(tr(0.10));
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
    pub canvas: Color,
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
            glass_hover_ink: h("#101010"),
            canvas: h("#101010"),
            raised: h("#181818"),
            floating: h("#1f1f1f"),
            well: h("#080808"),
            ink: h("#f2f2f2"),
            muted: h("#a8a8a8"),
            faint: h("#8a8a8a"),
            line: h("#ffffff14"),
            line_strong: h("#ffffff26"),
            hover: h("#ffffff0f"),
            press: h("#ffffff1a"),
            accent: h("#4762f0"),
            accent_hover: h("#3d56d9"),
            accent_press: h("#344bc2"),
            accent_text: h("#93a5ff"),
            accent_bg: h("#4762f029"),
            on_accent: h("#ffffff"),
            live: h("#93a5ff"),
            ok: h("#4cc38a"),
            warn: h("#e5a13a"),
            favorite: h("#f2c94c"),
            danger: h("#ff7b72"),
            danger_bg: h("#3a1b19"),
            tint_vary: h("#7fb6f5"),
            tint_edit: h("#b79cf2"),
            tint_upscale: h("#5fc9b8"),
            tint_animate: h("#f08fb4"),
            shadow: h("#000000"),
            glass: h("#0000009e"),
            glass_ink: h("#ffffff"),
            glass_muted: h("#e0e0e0"),
            glass_hover: h("#ffffff"),
            media_favorite: h("#f2c94c"),
            media_progress: h("#ffffff"),
            scrim_bottom: h("#000000b8"),
        }
    }
    pub fn light() -> Self {
        Self {
            glass_hover_ink: h("#101010"),
            canvas: h("#f3f3f3"),
            raised: h("#ffffff"),
            floating: h("#ffffff"),
            well: h("#e8e8e8"),
            ink: h("#141414"),
            muted: h("#595959"),
            faint: h("#616161"),
            line: h("#00000014"),
            line_strong: h("#00000026"),
            hover: h("#0000000d"),
            press: h("#00000017"),
            accent: h("#3a57e8"),
            accent_hover: h("#2f49cf"),
            accent_press: h("#2840b8"),
            accent_text: h("#2f49cf"),
            accent_bg: h("#3a57e81a"),
            on_accent: h("#ffffff"),
            live: h("#2f49cf"),
            ok: h("#176b42"),
            warn: h("#7a4f00"),
            favorite: h("#7a5600"),
            danger: h("#b42a23"),
            danger_bg: h("#fbe6e3"),
            tint_vary: h("#175f9e"),
            tint_edit: h("#5e3bb5"),
            tint_upscale: h("#0b6b5e"),
            tint_animate: h("#a62a5c"),
            shadow: h("#000000"),
            glass: h("#0000009e"),
            glass_ink: h("#ffffff"),
            glass_muted: h("#e0e0e0"),
            glass_hover: h("#ffffff"),
            media_favorite: h("#f2c94c"),
            media_progress: h("#ffffff"),
            scrim_bottom: h("#000000b8"),
        }
    }
}
pub struct StudioTheme {
    pub kit: Kit,
    pub dark: bool,
    pub p: Palette,
}
impl StudioTheme {
    pub fn backdrop(&self) -> Color {
        self.p.canvas.alpha(0.97)
    }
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

    /// A floating surface: `card` fill, a 1 px hairline and the soft shadow. The caller sets
    /// the radius (`R_MD` for popovers, `R_LG` for the composer).
    pub fn floating(&self, el: El) -> El {
        // Popovers grow out of what opened them and fade, rather than blink in.
        el.fill(self.p.floating)
            .border(1.0, self.p.line)
            .box_shadow(self.soft_shadow())
            .transition(
                rune::Transition::scale(0.96)
                    .combined(rune::Transition::offset(0.0, 4.0))
                    .combined(rune::Transition::opacity()),
            )
    }

    /// A quiet hairline outline for things that only inform (a keycap, a count, a status
    /// chip): 1 px, no shadow.
    pub fn outlined(&self, el: El) -> El {
        el.border(1.0, self.p.line)
    }
}
