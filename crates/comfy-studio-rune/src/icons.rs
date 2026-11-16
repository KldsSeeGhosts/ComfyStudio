use crate::pixel_icons;
use rune::Icon;

// Re-export Pixelarticons glyphs from `pixel_icons` under the names used across the app.
#[allow(unused_imports)]
pub use pixel_icons::{
    ALERT, ARCHIVE, BRANCH as GRAPH, CHECK, CHEVRON_DOWN, CHEVRON_LEFT, CHEVRON_RIGHT,
    CHEVRON_UP, CHIP, CLOCK, CLOSE, COPY, DOT, EXPAND, EYE, FILTER, FOLDER, GRID, IMAGE as GALLERY,
    MINIMIZE, MOON, MORE, ARCHIVE as PACKAGE, PIN, PIN_ON, PLAY, PLUS, RELOAD as REFRESH,
    SEARCH, SETTINGS, SIDEBAR, STAR, STAR_OFF, STOP, SUN, TERMINAL, TRASH, WORKFLOW as WORKFLOWS,
    WRENCH,
};

// Crisp 24x24 2-unit-cell pixel glyphs for icons not in `pixel_icons`.
pub static SPARK: Icon = Icon {
    name: "comfy-spark",
    view: 24.0,
    body: r#"<g fill="currentColor"><path d="M10 2h4v4h-4zM10 6h4v4h-4zM6 8h4v2H6zM14 8h4v2h-4zM2 10h20v4H2zM6 14h4v2H6zM14 14h4v2h-4zM10 14h4v4h-4zM10 18h4v4h-4z"/></g>"#,
};

pub static SAVE: Icon = Icon {
    name: "comfy-save",
    view: 24.0,
    body: r#"<g fill="currentColor"><path d="M4 2h12v2H4zM16 4h2v2h-2zM18 6h2v14h-2zM2 4h2v16H2zM4 20h16v2H4zM8 4h2v4H8zM12 4h2v4h-2zM6 8h10v2H6zM6 14h12v6H6zM8 16v2h8v-2z"/></g>"#,
};

pub static SERVER: Icon = Icon {
    name: "comfy-server",
    view: 24.0,
    body: r#"<g fill="currentColor"><path d="M2 4h20v2H2zM2 10h20v2H2zM2 6h2v4H2zM20 6h2v4h-2zM6 7h2v2H6zM2 14h20v2H2zM2 20h20v2H2zM2 16h2v4H2zM20 16h2v4h-2zM6 17h2v2H6z"/></g>"#,
};
