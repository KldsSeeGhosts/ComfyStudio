use crate::composer;
use crate::controls;
use crate::scenes;
use crate::stage;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use rune::{Color, El, col, el, scene_clock, text};

/// The Studio page in app mode: the prompt composer floats over a masonry feed of
/// generations, with the tune drawer and chip popovers in the overlay layer. With no
/// results and nothing queued, the composer moves into the centre of an empty page.
pub fn build_studio_app_mode(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    layer: &mut Vec<El>,
) -> El {
    let stars = scenes::starfield(t, reduced_motion, scene_clock().now);

    let (composer_card, composer_overlay) = composer::build_composer(s, t);
    if let Some(overlay) = composer_overlay {
        layer.push(overlay);
    }
    // The drawer goes in before its own dropdowns, so they paint and anchor above it.
    let mut drawer_popups = Vec::new();
    if let Some(drawer) = controls::build_tune_drawer(s, t, &mut drawer_popups) {
        layer.push(drawer);
    }
    layer.extend(drawer_popups);

    let has_feed = !s.results.is_empty() || !s.queue.is_empty();

    if !has_feed {
        let greeting = if t.dark {
            "What shall we paint tonight?"
        } else {
            "What shall we paint today?"
        };

        return el()
            .key("studio-app-mode")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.p.panel)
            .child(stars)
            .child(
                col()
                    .key("image-well")
                    .w_full()
                    .h_full()
                    .center()
                    .px(24.0)
                    .gap(10.0)
                    .child(text(greeting).font(Type::HERO).color(t.p.ink))
                    .child(
                        text("Write a prompt and press Generate.")
                            .font(Type::BODY)
                            .color(t.p.muted),
                    )
                    .child(
                        el()
                            .w_full()
                            .max_w(760.0)
                            .pt(14.0)
                            .child(composer_card),
                    )
                    // The feed is absent here; keep the key stable for tests and tours.
                    .child(el().key("filmstrip").size(0.0, 0.0)),
            );
    }

    let scrim = el()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .w_full()
        .h(160.0)
        .a11y_hidden()
        .linear_gradient(
            std::f32::consts::PI,
            [(0.0, Color::TRANSPARENT), (1.0, t.p.panel)],
        );

    let floating_composer = el()
        .pin(Some(0.0), None, Some(0.0), Some(20.0))
        .w_full()
        .center()
        // The press target keeps presses on the pill's padding from reaching tiles under it.
        .child(
            el().w_full()
                .max_w(760.0)
                .on_press(|_: &mut StudioApp| {})
                .child(composer_card),
        );

    el()
        .key("studio-app-mode")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.p.panel)
        .child(stars)
        .child(stage::build_feed(s, t, reduced_motion))
        .child(scrim)
        .child(floating_composer)
}
