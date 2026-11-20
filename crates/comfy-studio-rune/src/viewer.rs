use crate::pixel_icons;
use crate::scenes;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{GenerationResult, Prompt};
use comfy_core::workflows::{has_image_input, negative_prompt_text, prompt_text};
use rune::{
    El, Icon, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, memo, row, text,
};
use std::sync::atomic::{AtomicBool, Ordering};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: pixel_icons::EXPAND.name,
    view: pixel_icons::EXPAND.view,
    body: pixel_icons::EXPAND.body,
};

static VIEWER_ENTERED_NATIVE_FS: AtomicBool = AtomicBool::new(false);

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if !s.viewer_fullscreen {
        s.viewer_fullscreen = true;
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
        if VIEWER_ENTERED_NATIVE_FS.swap(false, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

pub fn step_fullscreen_result(s: &mut StudioApp, delta: isize) {
    if s.results.is_empty() {
        return;
    }
    let current_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().position(|r| &r.id == rid))
        .unwrap_or(0);
    let next_idx = (current_idx as isize + delta).clamp(0, s.results.len() as isize - 1) as usize;
    if let Some(res) = s.results.get(next_idx) {
        let id = res.id.clone();
        s.select_result(&id);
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

    let total = s.results.len();
    let selected_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().position(|r| &r.id == rid))
        .or_else(|| (!s.results.is_empty()).then_some(0));
    let selected_res = selected_idx.and_then(|i| s.results.get(i));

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

    if let Some(img) = active_img {
        image_col = image_col.child(
            el()
                .key("fullscreen-artwork")
                .aspect_fit(aspect.unwrap_or(1.0))
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.deep)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    } else if let Some(res) = selected_res {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.faint))
                .child(text(res.title.clone()).font(Type::BODY).color(t.p.muted)),
        );
    } else {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.faint))
                .child(
                    text("No image selected")
                        .font(Type::BODY)
                        .color(t.p.muted),
                ),
        );
    }

    let chevron = |glyph: &'static Icon, tip: &'static str, disabled: bool, delta: isize| {
        el().size(42.0, 42.0)
            .radius(21.0)
            .fill(t.p.card.alpha(0.55))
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
            el()
                .pin(Some(8.0), Some(0.0), None, Some(0.0))
                .center_y()
                .child(chevron(
                    &pixel_icons::CHEVRON_LEFT,
                    "Previous image",
                    prev_disabled,
                    -1,
                ))
                .key("fullscreen-prev"),
        )
        .child(
            el()
                .pin(None, Some(0.0), Some(8.0), Some(0.0))
                .center_y()
                .child(chevron(
                    &pixel_icons::CHEVRON_RIGHT,
                    "Next image",
                    next_disabled,
                    1,
                ))
                .key("fullscreen-next"),
        );

    let mut bottom_capsule = row()
        .key("fullscreen-controls")
        .h(34.0)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .radius(StudioTheme::R_LG)
        .fill(t.p.card.alpha(0.72))
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::SMALL)
                .color(t.p.muted),
        );

    if !s.follow_latest && !s.results.is_empty() {
        bottom_capsule = bottom_capsule.child(
            ui::button(
                "New image",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    if let Some(first) = s.results.first() {
                        let id = first.id.clone();
                        s.select_result(&id);
                    }
                },
            )
            .key("fullscreen-new-image"),
        );
    }

    image_col = image_col.child(
        el()
            .pin(Some(0.0), None, Some(0.0), Some(18.0))
            .w_full()
            .center()
            .child(bottom_capsule),
    );

    let window_width =
        memo::window_layout_with("fullscreen-viewer", |[_, _, w, _]| w).unwrap_or(1440.0);
    // Narrow windows keep the prompt, parameters and actions in a slimmer column.
    let info_width = if window_width >= 1100.0 { 340.0 } else { 280.0 };
    // During a followed live run the image is the preview, so no result's details or
    // Delete are shown beside it.
    let showing_preview = is_running && s.follow_latest && s.live_preview_image.is_some();
    let info = selected_res
        .filter(|_| !showing_preview)
        .map(|res| build_info_column(s, t, res, info_width));

    let close_btn = ui::icon_button(
        &pixel_icons::CLOSE,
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
            .fill(t.p.card.alpha(0.72))
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.coral))
            .child(
                row()
                    .key("fullscreen-progress-track")
                    .child(scenes::pixel_progress_bar(
                        24,
                        frac,
                        8.0,
                        8.0,
                        2.0,
                        t.p.coral,
                        t.p.line,
                    )),
            )
            .child(text(step_label).font(Type::SMALL).color(t.p.ink));

        overlay = overlay.child(
            el()
                .pin(Some(0.0), Some(14.0), Some(0.0), None)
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
        el()
            .pin(None, Some(58.0), Some(18.0), None)
            .size(38.0, 38.0)
            .radius(19.0)
            .fill(t.p.card.alpha(0.78))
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
        .fill(t.p.deep.alpha(0.96))
        .child(overlay);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    layer.push(viewer);
}

fn build_info_column(s: &StudioApp, t: &StudioTheme, res: &GenerationResult, width: f32) -> El {
    let prompt = prompt_text(&res.prompt);
    let negative = negative_prompt_text(&res.prompt)
        .map(|(_, _, text)| text.trim().to_string())
        .filter(|text| !text.is_empty());

    let mut scroller = col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .scroll(ScrollSpec { stick_bottom: false });

    if !prompt.trim().is_empty() {
        scroller = scroller.child(
            text(prompt.trim().to_string())
                .font(TextStyle::new(15.0, 400.0).lh(23.0))
                .color(t.p.ink)
                .wrap(),
        );
    }

    if let Some(negative) = negative {
        scroller = scroller.child(
            col()
                .gap(4.0)
                .child(text("Avoid").font(Type::SMALL).color(t.p.faint))
                .child(
                    text(negative)
                        .font(TextStyle::new(13.0, 400.0).lh(19.0))
                        .color(t.p.muted)
                        .wrap(),
                ),
        );
    }

    let params = parameter_rows(res);
    if !params.is_empty() {
        let mut list = col().w_full().gap(6.0);
        for (label, value) in params {
            list = list.child(
                row()
                    .w_full()
                    .items_start()
                    .gap(8.0)
                    .child(text(label).font(Type::SMALL).color(t.p.faint).w(76.0))
                    .child(
                        text(value)
                            .font(Type::SMALL)
                            .color(t.p.ink)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    ),
            );
        }
        scroller = scroller.child(list);
    }

    let mut actions = col().w_full().gap(6.0);
    {
        let rid = res.id.clone();
        let rid_all = res.id.clone();
        let rid_var = res.id.clone();
        let rid_input = res.id.clone();
        let rid_fav = res.id.clone();
        let rid_del = res.id.clone();
        let starred = s.favorites.contains(&res.id);
        let can_input = s
            .active_workflow()
            .map(|wf| has_image_input(&wf.prompt))
            .unwrap_or(false);
        let can_delete = s.can_delete_result(res);
        let rid_seed = res.id.clone();
        let rid_text = res.id.clone();

        actions = actions
            .child(
                ui::button(
                    "Reuse prompt",
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.reuse_result_prompt(&rid),
                )
                .w_full()
                .key("fullscreen-reuse-prompt"),
            )
            .child(
                ui::button(
                    "Reuse all inputs",
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.reuse_result_all(&rid_all),
                )
                .w_full()
                .key("fullscreen-reuse-all"),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        ui::button(
                            "Prompt text only",
                            ui::ButtonVariant::Ghost,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| s.copy_result_prompt(&rid_text),
                        )
                        .grow(1.0)
                        .key("fullscreen-copy-prompt"),
                    )
                    .child(
                        ui::button(
                            "Seed only",
                            ui::ButtonVariant::Ghost,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| s.reuse_result_seed(&rid_seed),
                        )
                        .grow(1.0)
                        .key("fullscreen-reuse-seed"),
                    ),
            )
            .child(
                ui::button(
                    "Make variations",
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.generate_variations(&rid_var),
                )
                .w_full()
                .key("fullscreen-variations"),
            );

        if can_input {
            actions = actions.child(
                ui::button(
                    "Use as input image",
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.use_result_as_input(&rid_input),
                )
                .w_full()
                .key("fullscreen-use-as-input"),
            );
        }

        actions = actions
            .child(
                ui::button(
                    if starred { "Unfavorite" } else { "Favorite" },
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| {
                        if !s.favorites.remove(&rid_fav) {
                            s.favorites.insert(rid_fav.clone());
                        }
                    },
                )
                .w_full()
                .key("fullscreen-fav"),
            );

        if can_delete {
            actions = actions.child(
                ui::button(
                    "Delete",
                    ui::ButtonVariant::Danger,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.delete_confirm_id = Some(rid_del.clone()),
                )
                .w_full()
                .key("fullscreen-delete"),
            );
        }
    }

    col()
        .key("fullscreen-info")
        .w(width)
        .h_full()
        .min_h(0.0)
        .pt(112.0)
        .pb(20.0)
        .px(22.0)
        .gap(14.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
        .child(scroller)
        .child(actions)
}

fn parameter_rows(res: &GenerationResult) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    push_row(&mut rows, "Workflow", res.workflow.clone());
    if let Some(model) = prompt_string(&res.prompt, &["ckpt_name", "unet_name", "model_name"]) {
        push_row(&mut rows, "Model", short_model(&model));
    }
    if let Some(dims) = res.dimensions
        && dims.width > 0
        && dims.height > 0
    {
        push_row(
            &mut rows,
            "Size",
            format!("{} \u{00d7} {}", dims.width, dims.height),
        );
    }
    if let Some(steps) = prompt_number(&res.prompt, &["steps"]) {
        push_row(&mut rows, "Steps", format_number(steps));
    }
    if let Some(cfg) = prompt_number(&res.prompt, &["cfg"]) {
        push_row(&mut rows, "CFG", format_number(cfg));
    }
    // Seeds are 64-bit; read the integer directly so large ones are not rounded.
    if let Some(seed) = prompt_value(&res.prompt, &["seed", "noise_seed"]).and_then(|v| {
        v.as_str()
            .map(str::to_string)
            .or_else(|| v.as_u64().map(|n| n.to_string()))
            .or_else(|| v.as_i64().map(|n| n.to_string()))
            .or_else(|| v.as_f64().map(format_number))
    }) {
        push_row(&mut rows, "Seed", seed);
    }
    if let Some(duration) = res.duration_secs {
        push_row(&mut rows, "Duration", format!("{duration:.1}s"));
    }
    push_row(&mut rows, "File", res.asset.filename.clone());
    rows
}

fn push_row(rows: &mut Vec<(String, String)>, label: &str, value: String) {
    if !value.trim().is_empty() {
        rows.push((label.to_string(), value));
    }
}

fn prompt_value<'a>(prompt: &'a Prompt, keys: &[&str]) -> Option<&'a serde_json::Value> {
    for key in keys {
        for node in prompt.values() {
            if let Some(value) = node.inputs.get(*key) {
                return Some(value);
            }
        }
    }
    None
}

fn prompt_string(prompt: &Prompt, keys: &[&str]) -> Option<String> {
    prompt_value(prompt, keys)
        .and_then(|value| value.as_str())
        .map(|text| text.to_string())
}

fn prompt_number(prompt: &Prompt, keys: &[&str]) -> Option<f64> {
    prompt_value(prompt, keys).and_then(|value| value.as_f64())
}

fn format_number(value: f64) -> String {
    if value.fract().abs() < 1e-9 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn short_model(name: &str) -> String {
    let base = name
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "safetensors" | "ckpt" | "pt" | "gguf"
            ) =>
        {
            stem.to_string()
        }
        _ => base.to_string(),
    }
}
