use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{ActionKind, GenerationResult};
use comfy_core::workflows::{negative_prompt_text, prompt_text, take_params};
use rune::{El, Icon, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, memo, row, text};
use std::sync::atomic::{AtomicBool, Ordering};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: icons::EXPAND.name,
    view: icons::EXPAND.view,
    body: icons::EXPAND.body,
};

static VIEWER_ENTERED_NATIVE_FS: AtomicBool = AtomicBool::new(false);

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if !s.viewer_fullscreen {
        s.viewer_fullscreen = true;
        if let Some(id) = s.selected_result_id.clone().filter(|id| {
            s.results
                .iter()
                .any(|r| &r.id == id && r.media == comfy_core::types::MediaKind::Video)
        }) {
            s.clip_hover(&id, true, s.reduced_motion.get())
        }
        // Drop focus from the prompt field so Esc and the arrow keys reach the viewer.
        tx.blur();
        if !VIEWER_ENTERED_NATIVE_FS.swap(true, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

pub fn close_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if s.viewer_fullscreen {
        s.viewer_fullscreen = false;
        s.stop_playback();
        if VIEWER_ENTERED_NATIVE_FS.swap(false, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

pub fn step_fullscreen_result(s: &mut StudioApp, delta: isize) {
    let visible = visible_results(s);
    if visible.is_empty() {
        return;
    }
    let current_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| visible.iter().position(|r| &r.id == rid))
        .unwrap_or(0);
    let next_idx = (current_idx as isize + delta).clamp(0, visible.len() as isize - 1) as usize;
    if let Some(res) = visible.get(next_idx) {
        let id = res.id.clone();
        s.select_result(&id);
    }
}
fn visible_results(s: &StudioApp) -> Vec<&GenerationResult> {
    if s.page == crate::state::Page::Gallery {
        crate::library_views::gallery_results(s)
    } else {
        s.feed_results()
            .filter(|r| !s.feed_favorites || s.favorites.contains(&r.id))
            .collect()
    }
}

/// The full screen detail view: the image on the left with edge chevrons, and a quiet
/// 340 px info column on the right with the prompt, parameters and actions.
pub fn mount_fullscreen_viewer(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    layer: &mut Vec<El>,
) {
    if !s.viewer_fullscreen {
        return;
    }

    let k = &t.kit;
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => Some((*step, *max_steps)),
        _ => None,
    };
    let is_running = live_run.is_some();

    let visible = visible_results(s);
    let total = visible.len();
    let selected_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| visible.iter().position(|r| &r.id == rid))
        .or_else(|| (!visible.is_empty()).then_some(0));
    let selected_res = selected_idx.and_then(|i| visible.get(i).copied());

    let active_img = if is_running && s.follow_latest {
        s.live_preview_image
            .as_ref()
            .or_else(|| selected_res.and_then(|r| s.result_images.get(&r.id)))
    } else {
        selected_res.and_then(|r| s.result_images.get(&r.id))
    };

    let aspect = active_img
        .and_then(|img| img.size())
        .filter(|[w, h]| *w > 0 && *h > 0)
        .map(|[w, h]| w as f32 / h as f32)
        .or_else(|| {
            selected_res
                .and_then(|r| r.dimensions)
                .filter(|d| d.width > 0 && d.height > 0)
                .map(|d| d.width as f32 / d.height as f32)
        });

    let pos_label = if let Some(idx) = selected_idx {
        format!("{} / {}", idx + 1, total)
    } else {
        "0 / 0".to_string()
    };
    let prev_disabled = selected_idx.is_none_or(|i| i == 0);
    let next_disabled = selected_idx.is_none_or(|i| i + 1 >= total);

    let mut image_col = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .center()
        .padding(64.0)
        .pt(64.0)
        .pb(72.0);

    if let Some(r) = selected_res.filter(|r| r.animated && (!is_running || !s.follow_latest)) {
        image_col = image_col.child(
            crate::compare::media(s, r, t, SurfaceFit::Fit)
                .key("fullscreen-artwork")
                .aspect_fit(aspect.unwrap_or(1.))
                .radius(16.)
                .clip_rounded(16.),
        );
    } else if let Some(img) = active_img {
        image_col = image_col.child(
            el().key("fullscreen-artwork")
                .aspect_fit(aspect.unwrap_or(1.0))
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.well)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    } else if let Some(res) = selected_res {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
                .child(text(res.title.clone()).font(Type::BODY).color(t.p.muted)),
        );
    } else {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
                .child(text("No image selected").font(Type::BODY).color(t.p.muted)),
        );
    }

    let chevron = |glyph: &'static Icon, tip: &'static str, disabled: bool, delta: isize| {
        el().size(42.0, 42.0)
            .radius(21.0)
            .fill(t.p.raised.alpha(0.55))
            .center()
            .child(
                ui::icon_button(glyph, tip, false, disabled, t, move |s: &mut StudioApp| {
                    step_fullscreen_result(s, delta)
                })
                .hover(t.p.ink.alpha(0.08)),
            )
    };

    image_col = image_col
        .child(
            el().pin(Some(8.0), Some(0.0), None, Some(0.0))
                .center_y()
                .child(chevron(
                    &icons::CHEVRON_LEFT,
                    "Previous image",
                    prev_disabled,
                    -1,
                ))
                .key("fullscreen-prev"),
        )
        .child(
            el().pin(None, Some(0.0), Some(8.0), Some(0.0))
                .center_y()
                .child(chevron(
                    &icons::CHEVRON_RIGHT,
                    "Next image",
                    next_disabled,
                    1,
                ))
                .key("fullscreen-next"),
        );

    let mut bottom_capsule = row()
        .key("fullscreen-controls")
        .h(36.0)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .radius(StudioTheme::R_LG)
        .fill(t.p.glass)
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::NUM)
                .color(t.p.glass_ink),
        );

    if !s.follow_latest && !s.results.is_empty() {
        bottom_capsule = bottom_capsule.child(
            ui::button(
                "New take",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    if let Some(first) = visible_results(s).first() {
                        let id = first.id.clone();
                        s.select_result(&id);
                    }
                },
            )
            .key("fullscreen-new-image"),
        );
    }
    if let Some(r) = selected_res.filter(|r| r.animated) {
        bottom_capsule = bottom_capsule.child(s.transport(vec![r.id.clone()], t))
    }

    image_col = image_col.child(
        el().pin(Some(0.0), None, Some(0.0), Some(18.0))
            .w_full()
            .center()
            .child(bottom_capsule),
    );

    let window_width =
        memo::window_layout_with("fullscreen-viewer", |[_, _, w, _]| w).unwrap_or(1440.0);
    // Narrow windows keep the prompt, parameters and actions in a slimmer column.
    let info_width = if window_width >= 1100.0 { 360.0 } else { 300.0 };
    // During a followed live run the image is the preview, so no result's details or
    // Delete are shown beside it.
    let showing_preview = is_running && s.follow_latest && s.live_preview_image.is_some();
    let info = selected_res
        .filter(|_| !showing_preview)
        .map(|res| build_info_column(s, t, res, info_width));

    let close_btn = ui::icon_button(
        &icons::CLOSE,
        "Close detail view",
        false,
        false,
        t,
        |_: &mut StudioApp| {},
    )
    .key("fullscreen-close")
    .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| close_fullscreen_viewer(s, tx));

    let mut overlay = col().absolute(0.0, 0.0).w_full().h_full();

    if let Some((step, max_steps)) = live_run {
        let frac = if max_steps > 0 {
            (step as f32 / max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let step_label = if max_steps > 0 {
            format!("{step} / {max_steps}")
        } else {
            "Developing".to_string()
        };
        let bar_pill = row()
            .key("fullscreen-live-step")
            .h(32.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .radius(StudioTheme::R_LG)
            .fill(t.p.raised.alpha(0.72))
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text))
            .child(
                row()
                    .key("fullscreen-progress-track")
                    .child(ui::progress(frac, 120.0, t)),
            )
            .child(text(step_label).font(Type::SMALL).color(t.p.ink));

        overlay = overlay.child(
            el().pin(Some(0.0), Some(14.0), Some(0.0), None)
                .w_full()
                .center()
                .child(bar_pill),
        );
    }

    overlay = overlay.child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(image_col)
            .child(info.unwrap_or_else(|| el().size(0.0, 0.0))),
    );
    overlay = overlay.child(
        el().pin(None, Some(58.0), Some(18.0), None)
            .size(38.0, 38.0)
            .radius(19.0)
            .fill(t.p.raised.alpha(0.78))
            .center()
            .child(close_btn),
    );

    let mut viewer = el()
        .key("fullscreen-viewer")
        .role("dialog")
        .label("Image detail")
        // Modal, so presses and Tab cannot reach the composer and feed underneath.
        // Esc goes through the app's overlay order first, so a confirmation opened from
        // here closes before the viewer does.
        .on_key(|s: &mut StudioApp, ev, _| match ev.key {
            rune::Key::Left => {
                step_fullscreen_result(s, -1);
                true
            }
            rune::Key::Right => {
                step_fullscreen_result(s, 1);
                true
            }
            _ => false,
        })
        .modal_tx(false, |s: &mut StudioApp, tx: &mut Tx| {
            s.dismiss_top_overlay();
            if !s.viewer_fullscreen {
                s.viewer_fullscreen = true;
                close_fullscreen_viewer(s, tx);
            }
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.backdrop())
        .child(overlay);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    layer.push(viewer);
}

fn build_info_column(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, width: f32) -> El {
    use ui::{ButtonSize::*, ButtonVariant::*};
    let mut body = col().grow(1.).min_h(0.).gap(16.).scroll(ScrollSpec {
        stick_bottom: false,
    });
    let mut header = row().gap(8.).center_y();
    if r.action.needs_source() {
        header = header.child(ui::action_badge(r.action, t))
    }
    let now = if s.demo_mode {
        1_763_201_000_000 + s.clock.max(0.) as u64 * 1000
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    };
    let minutes = now.saturating_sub(r.created) / 60000;
    let age = match minutes {
        0 => "Just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    };
    body = body.child(
        header
            .child(text(r.workflow.clone()).font(Type::LABEL).color(t.p.ink))
            .child(text(age).font(Type::SMALL).color(t.p.faint)),
    );
    if !r.animated {
        let available = s.available_actions();
        for pair in [
            [ActionKind::Vary, ActionKind::Edit],
            [ActionKind::Animate, ActionKind::Upscale],
        ] {
            let mut line = row().w_full().gap(8.);
            for a in pair {
                let id = r.id.clone();
                let disabled = !available[a as usize] || !s.eligible_source(r);
                let mut btn = ui::button_icon(
                    icons::action(a),
                    a.label(),
                    Secondary,
                    Md,
                    disabled,
                    t,
                    |_: &mut StudioApp| {},
                )
                .grow(1.)
                .key(format!("fullscreen-{}", a.label().to_lowercase()));
                if !disabled {
                    btn = btn.on_press_tx(move |s: &mut StudioApp, tx| {
                        close_fullscreen_viewer(s, tx);
                        s.arm_action(a, &id, true)
                    })
                }
                line = line.child(btn)
            }
            body = body.child(line)
        }
    }
    let id = r.id.clone();
    let toggle = id.clone();
    let fav = id.clone();
    body = body.child(
        row()
            .gap(6.)
            .child(
                ui::button(
                    "Rerun",
                    Secondary,
                    Md,
                    r.prompt.is_empty(),
                    t,
                    move |s: &mut StudioApp| s.rerun(&id),
                )
                .key("fullscreen-rerun"),
            )
            .child(
                ui::button(
                    if s.tray().contains(&toggle) {
                        "In compare"
                    } else {
                        "Compare"
                    },
                    Secondary,
                    Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.toggle_compare(&toggle),
                )
                .key("fullscreen-compare"),
            )
            .child(
                ui::icon_button(
                    if s.favorites.contains(&fav) {
                        &icons::STAR
                    } else {
                        &icons::STAR_OFF
                    },
                    "Favorite",
                    false,
                    false,
                    t,
                    move |s: &mut StudioApp| s.toggle_favorite(&fav),
                )
                .key("fullscreen-fav"),
            ),
    );
    let prompt = prompt_text(&r.prompt);
    if !prompt.is_empty() {
        let id = r.id.clone();
        body = body
            .child(
                text(prompt)
                    .font(TextStyle::new(15., 400.).lh(23.))
                    .color(t.p.ink)
                    .wrap(),
            )
            .child(
                ui::button(
                    "Copy to the prompt bar",
                    Ghost,
                    Sm,
                    false,
                    t,
                    move |s: &mut StudioApp| s.reuse_result_prompt(&id),
                )
                .key("fullscreen-copy-prompt"),
            )
    }
    if let Some((_, _, neg)) = negative_prompt_text(&r.prompt).filter(|(_, _, v)| !v.is_empty()) {
        body = body.child(
            col()
                .gap(4.)
                .child(ui::section_label("Avoid", t))
                .child(text(neg).font(Type::SMALL).color(t.p.muted).wrap()),
        )
    }
    let children: Vec<_> = s.children_of(&r.id).collect();
    if r.parent.is_some() || !children.is_empty() {
        let mut family = col().key("fullscreen-lineage").gap(6.);
        if let Some(id) = &r.parent {
            family = family.child(ui::section_label("Made from", t));
            if let Some(p) = s.feed_results().find(|x| &x.id == id) {
                let id = id.clone();
                family = family.child(
                    row()
                        .gap(8.)
                        .center_y()
                        .on_press(move |s: &mut StudioApp| s.select_result(&id))
                        .child(
                            crate::compare::media(s, p, t, SurfaceFit::Fill)
                                .size(56., 56.)
                                .clip_rounded(8.),
                        )
                        .child(
                            text(p.title.clone())
                                .font(Type::SMALL)
                                .color(t.p.ink)
                                .truncate()
                                .grow(1.),
                        )
                        .child(icon(&icons::CHEVRON_RIGHT, 14.).color(t.p.muted)),
                )
            } else {
                family = family.child(
                    text("The source is no longer in this project")
                        .font(Type::SMALL)
                        .color(t.p.faint),
                )
            }
        }
        if !children.is_empty() {
            let mut thumbs = row().flex_wrap().gap(6.);
            for child in children {
                let id = child.id.clone();
                thumbs = thumbs.child(
                    crate::compare::media(s, child, t, SurfaceFit::Fill)
                        .size(56., 56.)
                        .clip_rounded(8.)
                        .on_press(move |s: &mut StudioApp| s.select_result(&id))
                        .child(
                            el().absolute(4., 4.)
                                .size(6., 6.)
                                .radius(3.)
                                .fill(t.tint(child.action).0),
                        ),
                )
            }
            family = family
                .child(ui::section_label("Made into", t))
                .child(thumbs)
        }
        body = body.child(family)
    }
    let params = rune::memo(
        "viewer-take-params",
        (&r.id, s.takes_revision, t.dark),
        || {
            let mut params = col().gap(5.);
            for (k, v) in take_params(r) {
                if matches!(k.as_str(), "Prompt" | "Avoid") {
                    continue;
                }
                let is_seed = k == "Seed";
                let mut line = row()
                    .center_y()
                    .gap(6.)
                    .child(text(k).w(84.).color(t.p.faint).font(Type::SMALL))
                    .child(text(v).font(Type::NUM_LG).color(t.p.ink).grow(1.).wrap());
                if is_seed {
                    let id = r.id.clone();
                    line = line.child(
                        ui::icon_button(
                            &icons::SEED,
                            "Use this seed",
                            false,
                            false,
                            t,
                            move |s: &mut StudioApp| s.reuse_result_seed(&id),
                        )
                        .size(24., 24.)
                        .key("fullscreen-reuse-seed"),
                    )
                }
                params = params.child(line)
            }
            params
        },
    );
    let id = r.id.clone();
    let reuse = id.clone();
    body = body
        .child(params)
        .child(
            ui::button(
                "Open in graph",
                Secondary,
                Md,
                r.prompt.is_empty(),
                t,
                |_: &mut StudioApp| {},
            )
            .key("fullscreen-graph")
            .on_press_tx(move |s: &mut StudioApp, tx| {
                close_fullscreen_viewer(s, tx);
                s.open_result_in_graph(&id)
            }),
        )
        .child(
            ui::button(
                "Reuse all settings",
                Ghost,
                Sm,
                false,
                t,
                move |s: &mut StudioApp| s.reuse_result_all(&reuse),
            )
            .key("fullscreen-reuse-all"),
        )
        .child(
            text("This take keeps the exact graph that made it.")
                .font(Type::SMALL)
                .color(t.p.faint),
        );
    let mut panel = col()
        .key("fullscreen-info")
        .w(width)
        .h_full()
        .min_h(0.)
        .padding(20.)
        .pt(64.)
        .gap(16.)
        .border_sides([1., 0., 0., 0.], t.p.line)
        .child(body);
    if s.can_delete_result(r) {
        let id = r.id.clone();
        panel = panel.child(
            ui::button("Delete", Danger, Md, false, t, move |s: &mut StudioApp| {
                s.delete_confirm_id = Some(id.clone())
            })
            .key("fullscreen-delete")
            .w_full(),
        )
    }
    panel
}
