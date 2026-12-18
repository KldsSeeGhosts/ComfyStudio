use rune::Icon;
pub fn action(a: comfy_core::types::ActionKind) -> &'static Icon {
    use comfy_core::types::ActionKind::*;
    match a {
        Create => &CREATE,
        Vary => &VARY,
        Edit => &EDIT,
        Upscale => &UPSCALE,
        Animate => &ANIMATE,
    }
}
pub fn sheet(t: &crate::theme::StudioTheme, s: &crate::state::StudioApp) -> rune::El {
    use rune::{col, el, icon, row, text};
    let mut page = col()
        .w_full()
        .h_full()
        .padding(24.)
        .gap(12.)
        .fill(t.p.canvas);
    for chunk in ALL.chunks(8) {
        let mut line = row().w_full().gap(12.);
        for glyph in chunk {
            line = line.child(
                col()
                    .w(148.)
                    .gap(4.)
                    .child(
                        text(glyph.name.to_lowercase())
                            .font(crate::theme::Type::SMALL)
                            .color(t.p.muted),
                    )
                    .child(row().gap(6.).children(
                        [14., 16., 18., 20.].map(|size| icon(glyph, size).color(t.p.ink)),
                    )),
            )
        }
        page = page.child(line)
    }
    let mut marks = row()
        .items_center()
        .gap(12.)
        .child(icon(&crate::brand::MARK, 32.).color(t.p.accent));
    for size in [16, 32, 64, 128] {
        if let Some(cache) = &s.image_cache {
            marks = marks.child(
                el().size(size as f32, size as f32).pixels_fit(
                    cache
                        .rgba(size, size, crate::brand::rgba(size, 1.))
                        .pixels(),
                    rune::SurfaceFit::Fit,
                ),
            )
        }
    }
    page.child(marks)
}

macro_rules! line_icon {
    ($name:ident, $body:expr) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}
line_icon!(PLUS, r#"<path d="M12 5v14M5 12h14"/>"#);
line_icon!(MINUS, r#"<path d="M5 12h14"/>"#);
line_icon!(CLOSE, r#"<path d="M6 6l12 12M18 6L6 18"/>"#);
line_icon!(CHECK, r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#);
line_icon!(CHEVRON_DOWN, r#"<path d="M6 9l6 6 6-6"/>"#);
line_icon!(CHEVRON_UP, r#"<path d="M6 15l6-6 6 6"/>"#);
line_icon!(CHEVRON_LEFT, r#"<path d="M15 6l-6 6 6 6"/>"#);
line_icon!(CHEVRON_RIGHT, r#"<path d="M9 6l6 6-6 6"/>"#);
line_icon!(
    MORE,
    r#"<circle cx="5.5" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.4" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    DOT,
    r#"<circle cx="12" cy="12" r="4" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    SEARCH,
    r#"<circle cx="11" cy="11" r="6.25"/><path d="M15.6 15.6L20 20"/>"#
);
line_icon!(
    CREATE,
    r#"<path d="M12 4H7a3 3 0 0 0-3 3v10a3 3 0 0 0 3 3h10a3 3 0 0 0 3-3v-5M4 16l4-4q1-1 2 0l7 8"/><path d="M17 3Q17 7 13 7Q17 7 17 11Q17 7 21 7Q17 7 17 3Z" fill="currentColor"/>"#
);
line_icon!(
    GALLERY,
    r#"<rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/>"#
);
line_icon!(
    WORKFLOWS,
    r#"<rect x="3.5" y="4" width="7" height="6" rx="1.75"/><rect x="13.5" y="14" width="7" height="6" rx="1.75"/><path d="M10.5 7H13a4 4 0 0 1 4 4v3"/>"#
);
line_icon!(
    GRAPH,
    r#"<circle cx="6" cy="6" r="2.25"/><circle cx="6" cy="18" r="2.25"/><circle cx="18" cy="12" r="2.25"/><path d="M8.25 6C12.5 6 11.5 12 15.75 12M8.25 18C12.5 18 11.5 12 15.75 12"/>"#
);
line_icon!(
    MODELS,
    r#"<path d="M12 3.5l7.5 4.25v8.5L12 20.5l-7.5-4.25v-8.5z"/><path d="M4.5 7.75L12 12l7.5-4.25M12 12v8.5"/>"#
);
line_icon!(
    SERVER,
    r#"<rect x="4" y="4.5" width="16" height="6.5" rx="2"/><rect x="4" y="13" width="16" height="6.5" rx="2"/><circle cx="7.75" cy="7.75" r="1" fill="currentColor" stroke="none"/><circle cx="7.75" cy="16.25" r="1" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    SUN,
    r#"<circle cx="12" cy="12" r="3.75"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.64 5.64l1.41 1.41M16.95 16.95l1.41 1.41M18.36 5.64l-1.41 1.41M7.05 16.95l-1.41 1.41"/>"#
);
line_icon!(
    MOON,
    r#"<path d="M20 14.2A8 8 0 0 1 9.8 4 8 8 0 1 0 20 14.2z"/>"#
);
line_icon!(
    SETTINGS,
    r#"<path d="M12 3l7.8 4.5v9L12 21l-7.8-4.5v-9z"/><circle cx="12" cy="12" r="3"/>"#
);
line_icon!(
    SLIDERS,
    r#"<path d="M4 7.5h8.5M17.5 7.5H20M4 16.5h2.5M11.5 16.5H20"/><circle cx="15" cy="7.5" r="2.5"/><circle cx="9" cy="16.5" r="2.5"/>"#
);
line_icon!(
    VARY,
    r#"<path d="M4 12h3.5c3.5 0 3-5 6.5-5h5.5M7.5 12c3.5 0 3 5 6.5 5h5.5"/><path d="M17 4.5L19.5 7 17 9.5M17 14.5l2.5 2.5-2.5 2.5"/>"#
);
line_icon!(
    EDIT,
    r#"<path d="M4 20l1-4.5L15.5 5a2.12 2.12 0 0 1 3 3L8 18.5z"/><path d="M13.5 7l3.5 3.5"/>"#
);
line_icon!(
    ANIMATE,
    r#"<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M10.25 9.25v5.5L15 12z"/>"#
);
line_icon!(
    UPSCALE,
    r#"<rect x="4" y="12" width="8" height="8" rx="2"/><path d="M13.5 4.5h6v6M19.5 4.5L13 11"/>"#
);
line_icon!(
    INFINITY,
    r#"<path d="M12 12c-1.8-2.4-3.2-3.5-5-3.5a3.5 3.5 0 0 0 0 7c1.8 0 3.2-1.1 5-3.5s3.2-3.5 5-3.5a3.5 3.5 0 0 1 0 7c-1.8 0-3.2-1.1-5-3.5z"/>"#
);
line_icon!(
    RERUN,
    r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3l2.2 2.2"/><path d="M19.5 4.4v4.5H15"/>"#
);
line_icon!(
    STAR,
    r#"<path d="M12 7C8 1 1 6 4.5 12Q6 15 12 20Q18 15 19.5 12C23 6 16 1 12 7Z" fill="currentColor"/>"#
);
line_icon!(
    STAR_OFF,
    r#"<path d="M12 7C8 1 1 6 4.5 12Q6 15 12 20Q18 15 19.5 12C23 6 16 1 12 7Z"/>"#
);
line_icon!(
    COMPARE,
    r#"<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M12 2.5v19"/>"#
);
line_icon!(
    FOCUS,
    r#"<path d="M9 4H5a1 1 0 0 0-1 1v4M15 4h4a1 1 0 0 1 1 1v4M20 15v4a1 1 0 0 1-1 1h-4M9 20H5a1 1 0 0 1-1-1v-4"/><circle cx="12" cy="12" r="4"/>"#
);
line_icon!(
    EXPAND,
    r#"<path d="M9 4H5.5A1.5 1.5 0 0 0 4 5.5V9M15 4h3.5A1.5 1.5 0 0 1 20 5.5V9M20 15v3.5a1.5 1.5 0 0 1-1.5 1.5H15M9 20H5.5A1.5 1.5 0 0 1 4 18.5V15"/>"#
);
line_icon!(
    MINIMIZE,
    r#"<path d="M9 4v3.5A1.5 1.5 0 0 1 7.5 9H4M15 4v3.5A1.5 1.5 0 0 0 16.5 9H20M20 15h-3.5a1.5 1.5 0 0 0-1.5 1.5V20M9 20v-3.5A1.5 1.5 0 0 0 7.5 15H4"/>"#
);
line_icon!(
    TRASH,
    r#"<path d="M4.5 7h15M9.5 7V5.5A1.5 1.5 0 0 1 11 4h2a1.5 1.5 0 0 1 1.5 1.5V7M6.5 7l.8 11.1A2 2 0 0 0 9.3 20h5.4a2 2 0 0 0 2-1.9L17.5 7M10 11v5M14 11v5"/>"#
);
line_icon!(
    COPY,
    r#"<rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2.5"/><path d="M15.5 8.5v-2A2.5 2.5 0 0 0 13 4H6.5A2.5 2.5 0 0 0 4 6.5V13a2.5 2.5 0 0 0 2.5 2.5h2"/>"#
);
line_icon!(
    STOP,
    r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2.5" fill="currentColor" stroke="none"/>"#
);
line_icon!(ARROW_UP, r#"<path d="M12 19V5M6 11l6-6 6 6"/>"#);
line_icon!(
    PLAY,
    r#"<path d="M8 5.5v13l10.5-6.5z" fill="currentColor"/>"#
);
line_icon!(
    PAUSE,
    r#"<rect x="7" y="5.5" width="3.5" height="13" rx="1.25" fill="currentColor" stroke="none"/><rect x="13.5" y="5.5" width="3.5" height="13" rx="1.25" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    IMAGE,
    r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><circle cx="9" cy="10" r="1.75"/><path d="M4.5 17.5l4-4a1.5 1.5 0 0 1 2.1 0l5.9 5.9M14 16.5l1.4-1.4a1.5 1.5 0 0 1 2.1 0l2.9 2.9"/>"#
);
line_icon!(
    FILM,
    r#"<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4"/>"#
);
line_icon!(
    FOLDER,
    r#"<path d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.2a2 2 0 0 1 1.5.7l1 1.1a2 2 0 0 0 1.5.7H18a2.5 2.5 0 0 1 2.5 2.5v6.5A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5z"/>"#
);
line_icon!(
    LAYERS,
    r#"<path d="M12 3.5l8.5 4.25L12 12 3.5 7.75z"/><path d="M3.5 12l8.5 4.25L20.5 12M3.5 16.25l8.5 4.25 8.5-4.25"/>"#
);
line_icon!(
    CHIP,
    r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2.25"/><rect x="10" y="10" width="4" height="4" rx="1"/><path d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"/>"#
);
line_icon!(
    CLOCK,
    r#"<circle cx="12" cy="12" r="8"/><path d="M12 7.5V12l3 2"/>"#
);
line_icon!(
    ALERT,
    r#"<path d="M12 4.5L20.5 19h-17z"/><path d="M12 10v4"/><circle cx="12" cy="16.4" r="1" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    INFO,
    r#"<circle cx="12" cy="12" r="8"/><path d="M12 11.5v4.5"/><circle cx="12" cy="8.2" r="1" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    TERMINAL,
    r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M7.5 9.5l3 2.5-3 2.5M12.5 14.5h4"/>"#
);
line_icon!(
    EYE,
    r#"<path d="M3 12S6 5.75 12 5.75 21 12 21 12 18 18.25 12 18.25 3 12 3 12z"/><circle cx="12" cy="12" r="2.75"/>"#
);
line_icon!(
    PIN,
    r#"<path d="M9 4h6l-1 5.5 3 3.5H7l3-3.5z"/><path d="M12 13v7"/>"#
);
line_icon!(
    PIN_ON,
    r#"<path d="M9 4h6l-1 5.5 3 3.5H7l3-3.5z" fill="currentColor"/><path d="M12 13v7"/>"#
);
line_icon!(
    ARCHIVE,
    r#"<rect x="3.5" y="4.5" width="17" height="4.5" rx="1.5"/><path d="M5 9v8a2.5 2.5 0 0 0 2.5 2.5h9A2.5 2.5 0 0 0 19 17V9M10 13h4"/>"#
);
line_icon!(
    WRENCH,
    r#"<path d="M14.6 6.4a4.5 4.5 0 0 0-5.9 5.9L4 17v3h3l4.7-4.7a4.5 4.5 0 0 0 5.9-5.9l-2.9 2.9-2.4-.6-.6-2.4z"/>"#
);
line_icon!(
    SIDEBAR,
    r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M9.5 4.5v15"/>"#
);
line_icon!(
    GRID,
    r#"<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 4v16M4 12h16"/>"#
);
line_icon!(DIFF, r#"<path d="M12 4.5v8M8 8.5h8M8 18h8"/>"#);
line_icon!(
    SWAP,
    r#"<path d="M4 8.5h14M14.5 5L18 8.5 14.5 12M20 15.5H6M9.5 12L6 15.5 9.5 19"/>"#
);
line_icon!(
    SEED,
    r#"<rect x="4" y="4" width="16" height="16" rx="3.5"/><circle cx="8.75" cy="8.75" r="1.1" fill="currentColor" stroke="none"/><circle cx="15.25" cy="15.25" r="1.1" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.1" fill="currentColor" stroke="none"/>"#
);
line_icon!(
    LINEAGE,
    r#"<path d="M9 14L4.5 9.5 9 5M4.5 9.5H14a5.5 5.5 0 0 1 5.5 5.5v4"/>"#
);
line_icon!(
    COMPOSE,
    r#"<path d="M11 5H7a3 3 0 0 0-3 3v9a3 3 0 0 0 3 3h9a3 3 0 0 0 3-3v-4"/><path d="M10 14l.6-3L18 3.6a1.7 1.7 0 0 1 2.4 2.4L13 13.4z"/>"#
);
pub const ALL: &[&Icon] = &[
    &PLUS,
    &MINUS,
    &CLOSE,
    &CHECK,
    &CHEVRON_DOWN,
    &CHEVRON_UP,
    &CHEVRON_LEFT,
    &CHEVRON_RIGHT,
    &MORE,
    &DOT,
    &SEARCH,
    &CREATE,
    &GALLERY,
    &WORKFLOWS,
    &GRAPH,
    &MODELS,
    &SERVER,
    &SUN,
    &MOON,
    &SETTINGS,
    &SLIDERS,
    &VARY,
    &EDIT,
    &ANIMATE,
    &UPSCALE,
    &RERUN,
    &INFINITY,
    &STAR,
    &STAR_OFF,
    &COMPARE,
    &EXPAND,
    &FOCUS,
    &MINIMIZE,
    &TRASH,
    &COPY,
    &STOP,
    &ARROW_UP,
    &PLAY,
    &PAUSE,
    &IMAGE,
    &FILM,
    &FOLDER,
    &LAYERS,
    &CHIP,
    &CLOCK,
    &ALERT,
    &INFO,
    &TERMINAL,
    &EYE,
    &PIN,
    &PIN_ON,
    &ARCHIVE,
    &WRENCH,
    &SIDEBAR,
    &GRID,
    &DIFF,
    &SWAP,
    &SEED,
    &LINEAGE,
    &COMPOSE,
];
#[allow(unused_imports)]
pub use {
    ARCHIVE as PACKAGE, ARROW_UP as SEND, EDIT as PENCIL, GRAPH as BRANCH, RERUN as REFRESH,
    RERUN as RELOAD, SERVER as MONITOR, SLIDERS as FILTER,
};

#[cfg(test)]
mod tests {
    #[test]
    fn all_icons_fit_the_grid_and_render_with_the_text_color() {
        use std::collections::HashSet;
        assert_eq!(super::ALL.len(), 60);
        let mut names = HashSet::new();
        for icon in super::ALL {
            assert!(names.insert(icon.name));
            assert_eq!(icon.view, 24.);
            assert!(icon.body.contains("stroke=\"currentColor\"") && !icon.body.contains('#'));
            for size in [14, 16, 18, 20, 24] {
                let mask = rune::text::icon_coverage(icon, size);
                assert_eq!(mask.len(), (size * size) as usize);
                assert!(mask.iter().any(|p| *p > 0), "{}", icon.name);
                assert!(
                    mask.chunks_exact(size as usize)
                        .all(|row| row[0] == 0 && row[row.len() - 1] == 0),
                    "{}",
                    icon.name
                );
            }
        }
    }
}
