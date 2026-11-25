use crate::composer;
use crate::controls;
use crate::imports::IMAGE_EXTENSIONS;
use crate::stage;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use comfy_core::types::ActionKind;
use rune::{Color, El, col, el, row, text};

/// The Studio page in app mode: the prompt composer floats over a masonry feed of
/// generations, with the tune drawer and chip popovers in the overlay layer. With no
/// results and nothing queued, the composer moves into the centre of an empty page.
pub fn build_studio_app_mode(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    layer: &mut Vec<El>,
) -> El {
    // While the prompt bar floats over the full screen viewer, the page keeps an empty
    // slot, so the bar flies up into the viewer and back down when it closes.
    let composer_card = if crate::viewer::prompt_in_viewer(s) {
        el().key("prompt-composer-lent").w_full().h(0.0)
    } else {
        let (card, overlay) = composer::build_composer(s, t);
        if let Some(overlay) = overlay {
            layer.push(overlay);
        }
        card.matched("prompt-bar")
    };
    // The drawer goes in before its own dropdowns, so they paint and anchor above it.
    // With the prompt bar in the viewer, the drawer it opens goes above the viewer too.
    if !crate::viewer::prompt_in_viewer(s) {
        let mut drawer_popups = Vec::new();
        if let Some(drawer) = controls::build_tune_drawer(s, t, &mut drawer_popups) {
            layer.push(drawer);
        }
        layer.extend(drawer_popups);
    }

    let inset = if s.tune_drawer_open && !s.viewer_fullscreen {
        controls::TUNE_DRAWER_WIDTH
    } else {
        0.0
    };
    let has_feed = s.feed_results().next().is_some()
        || s.queue.iter().any(|j| s.job_in_project(j))
        || s.settled.iter().any(|j| s.job_in_project(j));

    if !has_feed {
        return with_image_drop(
            s,
            t,
            el().key("studio-app-mode")
                .pr(inset)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .fill(t.p.canvas)
                // A wide, low glow in the accent colour sits behind the prompt, so the
                // first screen feels lit rather than empty.
                .radial_gradient(
                    [0.5, 0.46],
                    [760.0, 420.0],
                    [
                        (0.0, t.p.accent.alpha(0.13)),
                        (0.55, t.p.accent.alpha(0.04)),
                        (1.0, Color::TRANSPARENT),
                    ],
                )
                // A band of dithered accent dots drifts behind the question.
                .child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .center_y()
                        .pb(140.0)
                        .a11y_hidden()
                        .child(crate::dither::field(s, t)),
                )
                .child(
                    col()
                        .key("image-well")
                        .w_full()
                        .h_full()
                        .center()
                        .px(24.0)
                        .gap(10.0)
                        .child(
                            text("What should we make?")
                                .font(Type::TITLE)
                                .color(t.p.ink)
                                .transition(crate::stage::tile_entrance()),
                        )
                        .child(el().w_full().max_w(780.0).pt(18.0).child(composer_card))
                        .child(
                            rune::row()
                                .pt(4.)
                                .gap(6.)
                                .center_y()
                                .opacity(0.8)
                                .child(crate::ui::keycap("mod+enter", t))
                                .child(text("to make it").font(Type::SMALL).color(t.p.faint)),
                        )
                        // The feed is absent here; keep the key stable for tests and tours.
                        .child(el().key("filmstrip").size(0.0, 0.0)),
                ),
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

    // The same accent glow pools under the prompt bar when the feed is full.
    let glow = el()
        .pin(Some(0.0), None, Some(inset), Some(0.0))
        .h(260.0)
        .a11y_hidden()
        .radial_gradient(
            [0.5, 1.0],
            [620.0, 220.0],
            [
                (0.0, t.p.accent.alpha(0.10)),
                (1.0, Color::TRANSPARENT),
            ],
        );

    let floating_composer = el()
        .pin(Some(0.0), None, Some(inset), Some(20.0))
        .center()
        // The press target keeps presses on the pill's padding from reaching tiles under it.
        .child(
            el().w_full()
                .max_w(760.0)
                .on_press(|_: &mut StudioApp| {})
                .child(composer_card),
        );

    with_image_drop(
        s,
        t,
        el().key("studio-app-mode")
            .pr(inset)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.p.canvas)
            .child(if s.single_view {
                crate::viewer::build_single_stage(s, t)
            } else {
                stage::build_feed(s, t, reduced_motion)
            })
            .child(scrim)
            .child(glow)
            .child(floating_composer),
    )
}

/// The whole Studio takes dropped images. While a drag is over it, three zones say
/// what the image can be for; dropping anywhere else just adds it to the feed.
fn with_image_drop(s: &StudioApp, t: &StudioTheme, root: El) -> El {
    let root = root
        .on_drop_files(|s: &mut StudioApp, files, _| {
            s.drop_hover = false;
            s.drop_zone = None;
            s.import_paths(files, None)
        })
        .accepts_extensions(IMAGE_EXTENSIONS)
        .on_drop_hover(|s: &mut StudioApp, over, _| s.drop_hover = over);
    if !(s.drop_hover || s.drop_zone.is_some()) {
        return root;
    }
    let available = s.available_actions();
    let zone = |action: ActionKind,
                glyph: &'static rune::Icon,
                title: &'static str,
                line: &'static str| {
        let on = s.drop_zone == Some(action);
        let ready = available[action as usize];
        col()
            .key(format!("drop-zone-{}", action.label().to_lowercase()))
            .w(220.0)
            .h(168.0)
            .padding(18.0)
            .gap(6.0)
            .justify_end()
            .radius(StudioTheme::R_LG)
            .fill(if on { t.p.accent_bg } else { t.p.floating })
            .border(
                if on { 2.0 } else { 1.0 },
                if on { t.p.accent } else { t.p.line_strong },
            )
            .child(rune::icon(glyph, 22.0).color(if on { t.p.accent_text } else { t.p.muted }))
            .child(rune::spacer())
            .child(
                text(title)
                    .font(Type::LABEL)
                    .color(if on { t.p.accent_text } else { t.p.ink }),
            )
            .child(
                text(if ready {
                    line
                } else {
                    "No workflow yet, so it goes in the feed"
                })
                .font(Type::SMALL)
                .color(t.p.muted)
                .wrap(),
            )
            .on_drop_files(move |s: &mut StudioApp, files, _| {
                s.drop_hover = false;
                s.drop_zone = None;
                s.import_paths(files, Some(action))
            })
            .accepts_extensions(IMAGE_EXTENSIONS)
            .on_drop_hover(move |s: &mut StudioApp, over, _| {
                if over {
                    s.drop_zone = Some(action)
                } else if s.drop_zone == Some(action) {
                    s.drop_zone = None
                }
            })
    };
    root.child(
        col()
            .key("drop-overlay")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .gap(18.0)
            .backdrop_blur(28.0)
            .fill(t.p.canvas.alpha(0.72))
            .transition(rune::Transition::opacity())
            .child(
                text("Drop it where it should go")
                    .font(Type::TITLE)
                    .color(t.p.ink),
            )
            .child(
                row()
                    .gap(12.0)
                    .child(zone(
                        ActionKind::Edit,
                        &crate::icons::EDIT,
                        "Edit",
                        "Change parts of it",
                    ))
                    .child(zone(
                        ActionKind::Vary,
                        &crate::icons::VARY,
                        "Vary",
                        "New takes on it",
                    ))
                    .child(zone(
                        ActionKind::Animate,
                        &crate::icons::ANIMATE,
                        "Animate",
                        "Make a short clip",
                    )),
            )
            .child(
                text("Anywhere else adds it to the feed")
                    .font(Type::SMALL)
                    .color(t.p.muted),
            ),
    )
}
