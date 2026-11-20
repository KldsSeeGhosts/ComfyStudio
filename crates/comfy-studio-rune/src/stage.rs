use crate::pixel_icons;
use crate::scenes;
use crate::state::{ActiveRunPhase, Page, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use crate::viewer::open_fullscreen_viewer;
use comfy_core::workflows::has_image_input;
use rune::{
    Cursor, El, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, scene_clock, spacer, text,
};

/// The Studio stage: the image well on the left and the results rail on the right.
pub fn build_stage(s: &StudioApp, t: &StudioTheme) -> El {
    row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(build_image_well(s, t, scene_clock().now))
        .child(build_results_rail(s, t))
}

fn build_image_well(s: &StudioApp, t: &StudioTheme, now: f64) -> El {
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            step,
            max_steps,
            started_at,
            ..
        } => Some((*step, *max_steps, *started_at)),
        _ => None,
    };
    let is_running = live_run.is_some();

    let selected_res = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().find(|r| &r.id == rid))
        .or_else(|| s.results.first());

    let active_img = if is_running {
        s.live_preview_image
            .as_ref()
            .or_else(|| selected_res.and_then(|r| s.result_images.get(&r.id)))
    } else {
        selected_res.and_then(|r| s.result_images.get(&r.id))
    };

    let mut well = col()
        .key("image-well")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(160.0)
        .px(24.0)
        .pt(20.0)
        .pb(8.0)
        .center()
        .gap(12.0);

    if let Some((step, max_steps, started_at)) = live_run {
        let frac = if max_steps > 0 {
            (step as f32 / max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let elapsed = if started_at > 0.0 && now >= started_at {
            now - started_at
        } else {
            0.0
        };
        let step_label = if max_steps > 0 {
            if elapsed > 0.05 {
                format!("STEP {step} / {max_steps} \u{00b7} {elapsed:.1} S")
            } else {
                format!("STEP {step} / {max_steps}")
            }
        } else {
            "DEVELOPING".to_string()
        };

        let mut frame_inner = el()
            .w_full()
            .h_full()
            .radius(4.0)
            .clip_rounded(4.0)
            .fill(t.p.deep)
            .center();

        if let Some(img) = active_img {
            frame_inner = frame_inner.child(
                el().key("stage-artwork")
                    .w_full()
                    .h_full()
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            frame_inner = frame_inner.child(
                col()
                    .center()
                    .gap(6.0)
                    .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.coral))
                    .child(
                        text("DEVELOPING")
                            .font(Type::PX_LABEL)
                            .color(t.p.coral),
                    ),
            );
        }

        // 1 px coral scan line stepping down the frame with progress.
        let scan_overlay = col()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .a11y_hidden()
            .child(el().w_full().grow(frac.max(0.001)))
            .child(el().w_full().h(1.0).fill(t.p.coral))
            .child(el().w_full().grow((1.0 - frac).max(0.001)));

        let live_frame = el()
            .w_full()
            .grow(1.0)
            .min_h(120.0)
            .radius(6.0)
            .fill(t.p.deep)
            .border(2.0, t.p.coral)
            .box_shadow(t.hard_shadow())
            .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
            .child(frame_inner)
            .child(scan_overlay);

        let progress_row = row()
            .gap(12.0)
            .center_y()
            .child(scenes::pixel_progress_bar(
                24,
                frac,
                10.0,
                8.0,
                2.0,
                t.p.coral,
                t.p.line,
            ))
            .child(text(step_label).font(Type::PX).color(t.p.ink));

        well = well.child(live_frame).child(progress_row);
    } else if let Some(img) = active_img {
        let res = selected_res;

        let frame = el()
            .w_full()
            .grow(1.0)
            .min_h(120.0)
            .radius(6.0)
            .fill(t.p.deep)
            .border(2.0, t.p.frame)
            .box_shadow(t.hard_shadow())
            .on_hover_change(|s: &mut StudioApp, hovered, _| s.stage_hovered = hovered)
            .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
            .child(
                el().key("stage-artwork")
                    .w_full()
                    .h_full()
                    .radius(4.0)
                    .clip_rounded(4.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );

        well = well.child(frame).child(image_action_bar(s, t, res));
    } else {
        // Harbour empty state
        let greeting = if t.dark {
            "What shall we paint tonight?"
        } else {
            "What shall we paint today?"
        };
        well = well.child(
            col()
                .center()
                .gap(14.0)
                .child(scenes::harbour_banner(440.0, 168.0, t))
                .child(text(greeting).font(Type::HERO).color(t.p.ink))
                .child(
                    text("Write a prompt below and press Generate.")
                        .font(Type::BODY)
                        .color(t.p.muted),
                ),
        );
    }

    well
}

/// SwarmUI's row under the current image: what it is, then the things you do with it.
fn image_action_bar(
    s: &StudioApp,
    t: &StudioTheme,
    res: Option<&comfy_core::types::GenerationResult>,
) -> El {
    let Some(r) = res else {
        return el();
    };
    let dims = r
        .dimensions
        .map(|d| format!("{}\u{00d7}{}", d.width, d.height))
        .unwrap_or_default();
    let dur = r
        .duration_secs
        .map(|d| format!("{d:.1} S"))
        .unwrap_or_default();
    let px_meta = [dims, dur]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("  ");

    let starred = s.favorites.contains(&r.id);
    let star_id = r.id.clone();
    let rid = r.id.clone();
    let can_input = s
        .active_workflow()
        .map(|wf| has_image_input(&wf.prompt))
        .unwrap_or(false);
    let can_delete = s.demo_mode || (s.helper_installed && r.by_studio);

    let mut bar = row()
        .key("image-actions")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(text(r.workflow.clone()).font(Type::SMALL).color(t.p.muted))
                .child(text(px_meta).font(Type::PX).color(t.p.faint)),
        )
        .child(spacer())
        .child(
            ui::icon_button(
                if starred {
                    &pixel_icons::STAR
                } else {
                    &pixel_icons::STAR_OFF
                },
                if starred { "Starred" } else { "Star" },
                starred,
                false,
                t,
                move |s: &mut StudioApp| {
                    if !s.favorites.remove(&star_id) {
                        s.favorites.insert(star_id.clone());
                    }
                },
            )
            .key("viewer-favorite"),
        )
        .child(
            ui::icon_button(
                &pixel_icons::COMPOSE,
                "Reuse prompt",
                false,
                false,
                t,
                {
                    let rid = rid.clone();
                    move |s: &mut StudioApp| s.reuse_result_prompt(&rid)
                },
            )
            .key("viewer-reuse-prompt"),
        )
        .child(
            ui::icon_button(
                &pixel_icons::RELOAD,
                "Reuse all inputs",
                false,
                false,
                t,
                {
                    let rid = rid.clone();
                    move |s: &mut StudioApp| s.reuse_result_all(&rid)
                },
            )
            .key("viewer-reuse-params"),
        )
        .child(
            ui::icon_button(
                &pixel_icons::COPY,
                "Generate variations",
                false,
                false,
                t,
                {
                    let rid = rid.clone();
                    move |s: &mut StudioApp| s.generate_variations(&rid)
                },
            )
            .key("viewer-variations"),
        );

    if can_input {
        bar = bar.child(
            ui::icon_button(
                &pixel_icons::IMAGE,
                "Use as input image",
                false,
                false,
                t,
                {
                    let rid = rid.clone();
                    move |s: &mut StudioApp| s.use_result_as_input(&rid)
                },
            )
            .key("viewer-use-as-input"),
        );
    }

    bar = bar.child(
        ui::icon_button(
            &pixel_icons::EXPAND,
            "Full screen",
            false,
            false,
            t,
            |_: &mut StudioApp| {},
        )
        .key("viewer-fullscreen-button")
        // `ui::icon_button` only takes `on_press`; fullscreen needs `Tx`, so the tx
        // handler replaces the no-op above.
        .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx)),
    );

    if can_delete {
        bar = bar.child(
            ui::icon_button(
                &pixel_icons::TRASH,
                "Delete image",
                false,
                false,
                t,
                {
                    let rid = rid.clone();
                    move |s: &mut StudioApp| s.delete_confirm_id = Some(rid.clone())
                },
            )
            .key("viewer-delete"),
        );
    }

    bar
}

/// The right-hand results rail. Empty when there is nothing running and no results, so the
/// stage keeps the full width; a zero-width element keeps the `filmstrip` key stable.
fn build_results_rail(s: &StudioApp, t: &StudioTheme) -> El {
    if s.results.is_empty() && s.queue.is_empty() {
        return el().key("filmstrip").w(0.0).h(0.0);
    }

    let mut rail_col = col().w_full().gap(8.0).px(8.0).py(12.0);

    // SwarmUI's "Auto swap to images": while on, each finished image takes the stage.
    let follow = s.follow_latest;
    rail_col = rail_col.child(
        row()
            .key("rail-follow")
            .role("switch")
            .label(if follow {
                "Stop following new images"
            } else {
                "Follow new images"
            })
            .cursor(Cursor::Pointer)
            .w(60.0)
            .h(24.0)
            .gap(4.0)
            .center()
            .radius(4.0)
            .fill(if follow { t.p.coral_bg } else { t.p.card })
            .border(1.0, if follow { t.p.coral } else { t.p.frame })
            .on_press(|s: &mut StudioApp| {
                s.follow_latest = !s.follow_latest;
                if s.follow_latest
                    && let Some(id) = s.results.first().map(|r| r.id.clone())
                {
                    s.selected_result_id = Some(id);
                }
            })
            .child(
                text("FOLLOW")
                    .font(Type::PX)
                    .color(if follow { t.p.coral } else { t.p.muted }),
            ),
    );

    for job in &s.queue {
        let is_live = job.running;
        let tile = col()
            .size(60.0, 60.0)
            .radius(4.0)
            .fill(if is_live { t.p.coral_bg } else { t.p.card })
            .border(1.0, if is_live { t.p.coral } else { t.p.brass })
            .center()
            .gap(3.0)
            .child(
                icon(
                    if is_live {
                        &pixel_icons::IMAGE
                    } else {
                        &pixel_icons::CLOCK
                    },
                    14.0,
                )
                .color(if is_live { t.p.coral } else { t.p.brass }),
            )
            .child(
                text(if is_live { "LIVE" } else { "QUEUED" })
                    .font(Type::PX)
                    .color(if is_live { t.p.coral } else { t.p.brass }),
            );
        rail_col = rail_col.child(tile);
    }

    const RAIL_LIMIT: usize = 24;
    for res in s.results.iter().take(RAIL_LIMIT) {
        let rid = res.id.clone();
        let is_sel = s.selected_result_id.as_deref() == Some(res.id.as_str());
        let mut tile = el()
            .key(format!("filmstrip-{}", res.prompt_id))
            .role("button")
            .label(res.title.clone())
            .cursor(Cursor::Pointer)
            .size(60.0, 60.0)
            .radius(4.0)
            .fill(t.p.deep)
            .on_press(move |s: &mut StudioApp| s.select_result(&rid));

        if let Some(img) = s.result_images.get(&res.id) {
            tile = tile.child(
                el().w_full()
                    .h_full()
                    .radius(2.0)
                    .clip_rounded(2.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
            );
        }

        if is_sel {
            tile = tile.border(2.0, t.p.coral).box_shadow(t.hard_shadow());
        } else {
            tile = t.outlined(tile);
        }

        rail_col = rail_col.child(tile);
    }

    if s.results.len() > RAIL_LIMIT {
        let extra = s.results.len() - RAIL_LIMIT;
        let more_chip = t
            .outlined(
                row()
                    .role("button")
                    .label(format!("{extra} more results"))
                    .cursor(Cursor::Pointer)
                    .w(60.0)
                    .h(26.0)
                    .radius(4.0)
                    .fill(t.p.card)
                    .center()
                    .child(text(format!("{extra} MORE")).font(Type::PX).color(t.p.muted)),
            )
            .on_press(|s: &mut StudioApp| s.page = Page::Gallery);
        rail_col = rail_col.child(more_chip);
    }

    el().key("filmstrip")
        .w(76.0)
        .h_full()
        .min_h(0.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(rail_col)
}
