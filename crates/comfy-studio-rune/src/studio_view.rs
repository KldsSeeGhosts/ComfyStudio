use crate::composer;
use crate::controls;
use crate::imports::IMAGE_EXTENSIONS;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use comfy_core::types::ActionKind;
use rune::{Color, El, col, el, row, text};

/// The Studio page in app mode: the stage, the take bar, this prompt's strip and the
/// prompt bar, with the tune drawer and chip popovers in the overlay layer. With no
/// results and nothing queued, the prompt bar moves into the centre of an empty page.
pub fn build_studio_app_mode(
    s: &StudioApp,
    t: &StudioTheme,
    _reduced_motion: bool,
    layer: &mut Vec<El>,
) -> El {
    let has_feed = s.feed_results().next().is_some()
        || s.queue.iter().any(|j| s.job_in_project(j))
        || s.settled.iter().any(|j| s.job_in_project(j));
    // The docked panel (brief 3.3) holds the prompt in this host when open, so the
    // floating composer is not drawn at all: one prompt field, one place.
    let panel_host = if s.single_view {
        crate::viewer::Host::Single
    } else {
        crate::viewer::Host::Feed
    };
    let sheet = s.sheet_active();
    let panel_here = (sheet || has_feed || s.inspecting_create())
        && !s.viewer_fullscreen
        && crate::panel::panel_open(s, panel_host);
    // The root rect is the content width itself (inside the rail or Mac
    // sidebar), measured from the element that carries this key. Reading a
    // key no element has would pin the fallback width forever.
    let content_w =
        rune::memo::window_layout_with("studio-app-mode", |[_, _, w, _]| w).unwrap_or(1440.0);
    let panel_w = if sheet {
        (content_w * 0.43).clamp(350., 550.).min((content_w - 352.).max(300.))
    } else {
        crate::panel::panel_width(content_w)
    };
    // While the prompt bar floats over the full screen viewer, the page keeps an empty
    // slot, so the bar flies up into the viewer and back down when it closes.
    let composer_card = if crate::viewer::prompt_in_viewer(s) || panel_here || s.inspecting_create() {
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
    // An open panel shows All controls inline instead of the drawer.
    if !crate::viewer::prompt_in_viewer(s) && !panel_here {
        let mut drawer_popups = Vec::new();
        if let Some(drawer) = controls::build_tune_drawer(s, t, &mut drawer_popups) {
            layer.push(drawer);
        }
        layer.extend(drawer_popups);
    }
    if panel_here
        && let Some(popups) = composer::build_panel_popovers(s, t)
    {
        layer.push(popups);
    }

    let inset = if panel_here {
        panel_w
    } else if s.tune_drawer_open && !s.viewer_fullscreen {
        controls::TUNE_DRAWER_WIDTH
    } else {
        0.0
    };
    let root_pr = if panel_here { 0.0 } else { inset };

    if !has_feed && !s.inspecting_create() && !sheet {
        return with_image_drop(
            s,
            t,
            el().key("studio-app-mode")
                .pr(root_pr)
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
                .child(crate::dither::canvas(t))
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
                            rune::icon(&crate::brand::MARK, 76.0)
                                .color(t.p.accent)
                                .a11y_hidden(),
                        )
                        .child(
                            text("What should we make?")
                                .font(Type::HERO)
                                .color(t.p.ink)
                                .transition(crate::stage::tile_entrance()),
                        )
                        .child(el().w_full().max_w(880.0).pt(18.0).child(composer_card))
                        .child(
                            rune::row()
                                .pt(4.)
                                .gap(6.)
                                .center_y()
                                .child(crate::ui::keycap("mod+enter", t))
                                .child(text("to make it").font(Type::SMALL).color(t.p.faint)),
                        )
                        // The feed is absent here; keep the key stable for tests and tours.
                        .child(el().key("filmstrip").size(0.0, 0.0)),
                ),
        );
    }

    // Create is a place to make pictures, not a second Gallery: the stage (one picture
    // by default, or each workflow's newest take side by side when comparing), the take
    // bar under it, and the prompt bar at the foot of the page. Nothing scrolls
    // under the prompt bar, so nothing hides behind it.
    let main_w = content_w - if sheet { panel_w + 16. } else { inset };
    let stage = if sheet && !has_feed {
        col().key("image-well").w_full().h_full().center().gap(12.)
            .child(rune::icon(&crate::brand::MARK, 64.).color(t.p.satin).a11y_hidden())
            .child(
                text("Your first take will appear here")
                    .font(if main_w < 360. { Type::HEADING } else { Type::TITLE })
                    .color(t.p.muted),
            )
            .child(el().key("filmstrip").size(0.,0.))
    } else if s.single_view || s.inspecting_create() {
        crate::viewer::build_single_stage(s, t)
    } else {
        crate::create_view::side_by_side(s, t)
    };
    let mut main = col()
        .key("create-main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(el().key("create-stage-host").w_full().grow(1.0).min_h(0.0).child(stage));
    if !s.inspecting_create() && has_feed {
        if let Some(notice) = crate::create_view::settled_notice(s, t) {
            main = main.child(notice);
        }
        main = main.child(crate::create_view::take_bar(s, t, main_w));
        // The sheet keeps recent takes visible across random prompt changes.
        // Compare groups by prompt. Short windows give the height to the stage.
        let content_h = rune::memo::window_layout_with("studio-app-mode", |[_, _, _, h]| h)
            .unwrap_or(900.0);
        if (sheet && content_h >= 540.)
            || (!s.single_view && content_h >= crate::create_view::STRIP_MIN_PAGE_H)
        {
            main = main.child(crate::create_view::strip(s, t, main_w));
        }
    }
    let composer_here = !(crate::viewer::prompt_in_viewer(s) || panel_here || s.inspecting_create());
    main = main.child(if composer_here {
        el().key("create-composer-host").w_full()
            .px(20.0)
            .pt(4.0)
            .pb(20.0)
            .center()
            // The press target keeps presses on the bar's padding from reaching the page.
            .child(
                el().w_full()
                    .max_w(880.0)
                    .on_press(|_: &mut StudioApp| {})
                    .child(composer_card),
            )
    } else {
        composer_card
    });

    with_image_drop(
        s,
        t,
        el().key("studio-app-mode")
            .pr(root_pr)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(t.p.canvas)
            .child(if s.inspecting_create() || s.viewer_fullscreen {
                el().absolute(0.0, 0.0)
            } else {
                crate::dither::canvas(t)
            })
            .child(if sheet {
                row().w_full().grow(1.).min_h(0.).pl(16.).py(12.)
                    .child(crate::panel::build_create_panel(s, t, panel_w, layer))
                    .child(main)
            } else if panel_here {
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(main)
                    .child(crate::panel::build_create_panel(s, t, panel_w, layer))
            } else {
                row().w_full().grow(1.0).min_h(0.0).child(main)
            }),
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
