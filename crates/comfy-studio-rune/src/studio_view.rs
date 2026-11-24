use crate::stage;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use rune::{Color, El, col, el, text};

/// The Studio page in app mode: the prompt composer floats over a masonry feed of
/// generations. With no results and nothing queued, the composer moves into the centre of
/// an empty page. `composer_card` is `None` while the detail view hosts the composer.
pub fn build_studio_app_mode(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    composer_card: Option<El>,
) -> El {
    // With the Tune drawer open the page gives up the drawer's width, so the feed reflows
    // and the composer re-centres in the space left of it.
    let inset = drawer_inset(s);
    let has_feed = s.feed_results().next().is_some() || s.queue.iter().any(|j| s.job_in_project(j));

    if !has_feed {
        let greeting = s
            .project()
            .map_or_else(|| "Main".into(), |p| p.name.clone());

        return el()
            .key("studio-app-mode")
            .pr(inset)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.p.canvas)
            .child(
                col()
                    .key("image-well")
                    .w_full()
                    .h_full()
                    .center()
                    .px(24.0)
                    .gap(10.0)
                    .child(text(greeting).font(Type::TITLE).color(t.p.ink))
                    .child(
                        text("Describe an image to start. Every take keeps its workflow and settings, and stays in this project.")
                            .font(Type::BODY)
                            .color(t.p.muted),
                    )
                    .child(
                        el()
                            .w_full()
                            .max_w(760.0)
                            .pt(14.0)
                            .children(composer_card),
                    )
                    .child(rune::row().gap(6.).center_y()
                        .child(crate::ui::keycap("mod+enter", t)).child(text("to generate").font(Type::SMALL).color(t.p.faint))
                        .child(crate::ui::keycap("mod+g", t)).child(text("for the graph").font(Type::SMALL).color(t.p.faint)))
                    // The feed is absent here; keep the key stable for tests and tours.
                    .child(el().key("filmstrip").size(0.0, 0.0)),
            );
    }

    let scrim = el()
        .pin(Some(0.0), None, Some(inset), Some(0.0))
        .h(160.0)
        .a11y_hidden()
        .linear_gradient(
            std::f32::consts::PI,
            [(0.0, Color::TRANSPARENT), (1.0, t.p.canvas)],
        );

    let mut page = el()
        .key("studio-app-mode")
        .pr(inset)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(stage::build_feed(s, t, reduced_motion))
        .child(scrim);
    if let Some(card) = composer_card {
        page = page.child(
            el().pin(Some(0.0), None, Some(inset), Some(20.0))
                .center()
                // The press target keeps presses on the pill's padding from reaching tiles.
                .child(
                    el().w_full()
                        .max_w(760.0)
                        .on_press(|_: &mut StudioApp| {})
                        .child(card),
                ),
        );
    }
    page
}

/// The trailing inset the Tune drawer takes from the Studio page while it is open.
pub fn drawer_inset(s: &StudioApp) -> f32 {
    if s.tune_drawer_open && s.can_open_tune_drawer() && !s.viewer_fullscreen {
        crate::controls::TUNE_DRAWER_WIDTH
    } else {
        0.0
    }
}
