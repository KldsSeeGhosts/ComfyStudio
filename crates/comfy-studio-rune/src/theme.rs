//! Pixel Voyage for Comfy Studio: the palette, type and surface language of the app.
//!
//! One continuous canvas carries every page. `bg` and `panel` are the same colour, `card`
//! lifts one step, `deep` sinks one step and `line` is a hairline. Nothing draws a hard
//! frame or a hard offset shadow; surfaces that float use the blurred `soft_shadow`.
//!
//! Pixel type stays in the identity only: the wordmark, numeric readouts during a live run
//! and the scene art. Everything else, including section labels and chips, uses Inter; page
//! titles and greetings use Source Serif 4.

use rune::color::hex;
use rune::{Color, El, Family, Shadow, TextStyle};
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
pub const PIXEL_FAMILY: &str = "Departure Mono";
pub const SERIF_FAMILY: &str = "Source Serif 4";

/// Bundled faces, passed to `AppSpec::fonts`.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/SourceSerif4Variable.ttf"),
    include_bytes!("../assets/fonts/DepartureMono-Regular.otf"),
];

/// Height of the app-drawn titlebar (`rune::Titlebar`). The top bar fills it.
pub const TITLEBAR_HEIGHT: f32 = 44.0;

const fn pixel(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0)
        .lh(size + 3.0)
        .family(Family::Named(PIXEL_FAMILY))
}

/// Departure Mono is drawn on an 11 px grid. Chrome uses 11 or 13; 22 is for counters.
pub struct Type;
impl Type {
    /// Counts, values on chips, status words, keycaps.
    pub const PX: TextStyle = pixel(11.0).features("'tnum' 1");
    /// Section labels: uppercase text with a little air between letters.
    pub const PX_LABEL: TextStyle = pixel(11.0).tracking(0.6);
    /// The top bar wordmark.
    pub const PX_WORDMARK: TextStyle = pixel(13.0).tracking(-0.3);
    /// Big counters.
    #[allow(dead_code)]
    pub const PX_BIG: TextStyle = pixel(22.0).tracking(-1.0);
    /// Page titles (Gallery, Server, ...).
    pub const TITLE: TextStyle = TextStyle::new(30.0, 500.0)
        .lh(36.0)
        .tracking(-0.45)
        .family(Family::Named(SERIF_FAMILY));
    /// The studio greeting over an empty stage.
    pub const HERO: TextStyle = TextStyle::new(34.0, 500.0)
        .lh(40.0)
        .tracking(-0.5)
        .family(Family::Named(SERIF_FAMILY));
    /// Card and dialog titles.
    pub const HEADING: TextStyle = TextStyle::new(18.0, 600.0)
        .lh(24.0)
        .tracking(-0.2)
        .family(Family::Named(SERIF_FAMILY));
    pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0).tracking(-0.10);
    pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0).tracking(-0.08);
    pub const SMALL: TextStyle = TextStyle::new(12.0, 420.0).lh(16.0);
    /// Section headings: small, medium weight, quiet.
    pub const SECTION: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).tracking(0.15);
    /// The prompt: the one large reading field in the app.
    pub const PROMPT: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0).tracking(-0.12);
}

/// The Pixel Voyage colours. Night is the dark theme, day the light theme.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Window, sidebar, top bar.
    pub bg: Color,
    /// Main pane surface.
    pub panel: Color,
    /// Composer, menus, popovers, cards.
    pub card: Color,
    /// Deepest surface: the image well, code and logs.
    pub deep: Color,
    pub ink: Color,
    pub muted: Color,
    /// Paths, node ids, secondary metadata. Opaque, 4.5:1 or better.
    pub faint: Color,
    /// Hairlines.
    pub line: Color,
    /// 2 px pixel borders.
    pub frame: Color,
    /// 1 px resting edge of text fields.
    pub field_line: Color,
    /// The hard 2 px offset shadow.
    pub shadow: Color,
    /// Neutral fill for sliders and tracks (ink or sea toned, never coral).
    pub slider_fill: Color,
    /// Primary accent: Generate, active markers, live progress, focus.
    pub coral: Color,
    pub coral_bg: Color,
    pub on_coral: Color,
    /// Needs attention: queued counts, warnings, favourites.
    pub brass: Color,
    pub on_brass: Color,
    /// Working, connected, links, done.
    pub sea: Color,
    pub sea_bg: Color,
    /// Destructive or failed actions and states.
    pub danger: Color,
    pub danger_bg: Color,
    /// Succeeded, connected, done.
    pub ok: Color,
    /// Needs attention.
    pub warn: Color,
    /// Scene art.
    pub sky_top: Color,
    pub sky_bottom: Color,
    pub star: Color,
    pub water: Color,
    pub water_deep: Color,
    pub crest: Color,
}

fn h(s: &str) -> Color {
    hex(s).unwrap()
}

impl Palette {
    pub fn night() -> Self {
        Self {
            bg: h("#0b101d"),
            panel: h("#0b101d"),
            card: h("#151d30"),
            deep: h("#070b14"),
            ink: h("#f0f4fc"),
            muted: h("#9fb0cc"),
            faint: h("#68789a"),
            line: h("#f4efe312"),
            frame: h("#f4efe32b"),
            field_line: h("#f4efe324"),
            shadow: h("#060a13"),
            slider_fill: h("#7ab4d2"),
            coral: h("#e07a54"),
            coral_bg: h("#e07a5429"),
            on_coral: h("#1a0f0a"),
            brass: h("#d3ba6b"),
            on_brass: h("#1a0f0a"),
            sea: h("#7ab4d2"),
            sea_bg: h("#24406a"),
            danger: h("#f0a39c"),
            danger_bg: h("#2f2126"),
            ok: h("#8ed2a8"),
            warn: h("#d3ba6b"),
            sky_top: h("#2d3c5f"),
            sky_bottom: h("#121a2b"),
            star: h("#f4efe3"),
            water: h("#2e5488"),
            water_deep: h("#203d68"),
            crest: h("#8cc0d8"),
        }
    }

    pub fn day() -> Self {
        Self {
            bg: h("#f6f3ec"),
            panel: h("#f6f3ec"),
            card: h("#fffdf7"),
            deep: h("#eae4d6"),
            ink: h("#1a2438"),
            muted: h("#4b5d7a"),
            faint: h("#7d8aa3"),
            line: h("#1f253812"),
            frame: h("#1f25382b"),
            field_line: h("#1f25382e"),
            shadow: h("#1f25384d"),
            slider_fill: h("#2b7a6e"),
            coral: h("#d2643c"),
            coral_bg: h("#d2643c1f"),
            on_coral: h("#1a0f0a"),
            brass: h("#7e602b"),
            on_brass: h("#fffdf7"),
            sea: h("#1f6d62"),
            sea_bg: h("#d6ebe4"),
            danger: h("#a33e38"),
            danger_bg: h("#f3ddd6"),
            ok: h("#2b7a4f"),
            warn: h("#7e602b"),
            sky_top: h("#7fbfe0"),
            sky_bottom: h("#b9e0ee"),
            star: h("#fffdf7"),
            water: h("#3f9a8c"),
            water_deep: h("#2b7a6e"),
            crest: h("#d6f1ea"),
        }
    }
}

pub struct StudioTheme {
    pub kit: Kit,
    pub dark: bool,
    pub p: Palette,
    // Older names, kept so every view reads the same palette until Wave 1 removes them.
    #[allow(dead_code)]
    pub well: Color,
    #[allow(dead_code)]
    pub well_border: Color,
    #[allow(dead_code)]
    pub live: Color,
    #[allow(dead_code)]
    pub live_wash: Color,
    #[allow(dead_code)]
    pub ok: Color,
    #[allow(dead_code)]
    pub warn: Color,
    #[allow(dead_code)]
    pub fault: Color,
    #[allow(dead_code)]
    pub canvas_bg: Color,
    #[allow(dead_code)]
    pub canvas_grid: Color,
    #[allow(dead_code)]
    pub node_bg: Color,
    #[allow(dead_code)]
    pub node_header: Color,
}

impl StudioTheme {
    pub fn build(dark: bool) -> Self {
        let p = if dark { Palette::night() } else { Palette::day() };

        let mut kit = Kit::from_palette(PaletteSeed {
            bg: p.panel,
            fg: p.ink,
            accent: p.coral,
        });
        kit.c.border_focus = p.coral;
        kit.radius.sm = Self::R_SM;
        kit.radius.md = Self::R_MD;
        kit.radius.lg = 16.0;

        Self {
            kit,
            dark,
            p,
            well: p.deep,
            well_border: p.frame,
            live: p.coral,
            live_wash: p.coral_bg,
            ok: p.sea,
            warn: p.brass,
            fault: p.danger,
            canvas_bg: p.deep,
            canvas_grid: p.line,
            node_bg: p.card,
            node_header: p.sea_bg,
        }
    }

    pub fn wire_color(&self, dtype: &str) -> Color {
        let p = &self.p;
        match dtype {
            "MODEL" => h(if self.dark { "#b39ddb" } else { "#5b4a8a" }),
            "CLIP" => p.brass,
            "VAE" => p.danger,
            "CONDITIONING" => p.coral,
            "LATENT" => h(if self.dark { "#e08fb5" } else { "#9a3f6a" }),
            "IMAGE" => p.sea,
            _ => p.muted,
        }
    }

    /// Corner radii for the soft surfaces: controls, cards and tiles, floating panels.
    pub const R_SM: f32 = 8.0;
    pub const R_MD: f32 = 12.0;
    /// The composer and other large floating surfaces.
    #[allow(dead_code)]
    pub const R_LG: f32 = 22.0;

    /// Kept for call sites that still name the old frame. Returns the soft shadow now; new
    /// code should call [`StudioTheme::soft_shadow`].
    pub fn hard_shadow(&self) -> Shadow {
        self.soft_shadow()
    }

    /// A floating surface frame: a 1 px hairline plus the blurred shadow. Pressable panels,
    /// menus, dialogs and the image frame.
    pub fn framed(&self, el: El) -> El {
        el.border(1.0, self.p.line).box_shadow(self.soft_shadow())
    }

    /// The blurred shadow under anything that floats over the canvas: the composer,
    /// popovers, drawers, dialogs.
    pub fn soft_shadow(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 12.0,
            blur: 40.0,
            spread: 0.0,
            color: self.p.shadow.alpha(if self.dark { 0.55 } else { 0.18 }),
            inset: false,
        }
    }

    /// A floating surface: `card` fill, a 1 px hairline and the soft shadow. The caller sets
    /// the radius (`R_MD` for popovers, `R_LG` for the composer).
    pub fn floating(&self, el: El) -> El {
        el.fill(self.p.card)
            .border(1.0, self.p.line)
            .box_shadow(self.soft_shadow())
    }

    /// A quiet hairline outline for things that only inform (a keycap, a count, a status
    /// chip): 1 px, no shadow.
    pub fn outlined(&self, el: El) -> El {
        el.border(1.0, self.p.line)
    }
}
