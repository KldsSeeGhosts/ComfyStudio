use crate::composer;
use crate::controls;
use crate::scenes;
use crate::stage;
use crate::state::StudioApp;
use crate::theme::StudioTheme;
use rune::{El, col, el, row, scene_clock};

/// The Studio page in app mode: the stage well and results rail, the floating prompt
/// composer under them, and the tune drawer plus chip popovers in the overlay layer.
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
    if let Some(drawer) = controls::build_tune_drawer(s, t, layer) {
        layer.push(drawer);
    }

    let foreground = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(stage::build_stage(s, t))
        .child(
            row()
                .w_full()
                .px(16.0)
                .pb(4.0)
                .center()
                .child(stage::build_filmstrip(s, t)),
        )
        .child(
            row()
                .w_full()
                .px(16.0)
                .pb(16.0)
                .pt(4.0)
                .center()
                .child(composer_card),
        );

    el().key("studio-app-mode")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.p.panel)
        .child(stars)
        .child(foreground)
}
