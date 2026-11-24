use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::GenerationResult;
use comfy_core::workflows::{negative_prompt_text, prompt_text, take_params};
use rune::{
    El, Icon, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, memo, row, spacer, text,
};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: icons::EXPAND.name,
    view: icons::EXPAND.view,
    body: icons::EXPAND.body,
};

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if s.viewer_fullscreen {
        return;
    }
    s.viewer_fullscreen = true;
    // The detail view covers the window, so nothing from the page under it stays open.
    s.tile_menu = None;
    s.project_open = false;
    s.project_rename = None;
    s.queue_popover_open = false;
    s.generate_menu_open = false;
    s.open_chip = None;
    s.sidebar.set_open(false);
    if let Some(id) = s.selected_result_id.clone().filter(|id| {
        s.results
            .iter()
            .any(|r| &r.id == id && r.media == comfy_core::types::MediaKind::Video)
    }) {
        s.clip_hover(&id, true, s.reduced_motion.get())
    }
    // Drop focus from the prompt field so Esc and the arrow keys reach the viewer.
    tx.blur();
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

/// Show the newest take and keep following new ones.
pub fn show_latest(s: &mut StudioApp) {
    if let Some(id) = visible_results(s).first().map(|r| r.id.clone()) {
        s.select_result(&id);
    }
    s.follow_latest = true;
}

/// The take currently shown in the detail viewer, matching its visible list and fallback.
pub fn displayed_result(s: &StudioApp) -> Option<&GenerationResult> {
    let visible = visible_results(s);
    s.selected_result_id
        .as_ref()
        .and_then(|rid| visible.iter().find(|r| &r.id == rid).copied())
        .or_else(|| visible.first().copied())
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

/// The in-window detail view: a column with the top bar, the artwork between its chevrons,
/// the clip transport and the composer, beside an optional fixed-width info panel.
pub fn mount_fullscreen_viewer(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    chrome: rune::ChromeInsets,
    composer: Option<El>,
    layer: &mut Vec<El>,
) {
    if !s.viewer_fullscreen {
        return;
    }

    let k = &t.kit;
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            prompt_id,
            step,
            max_steps,
            started_at,
            ..
        } => Some((prompt_id.clone(), *step, *max_steps, *started_at)),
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

    let window_width =
        memo::window_layout_with("fullscreen-viewer", |[_, _, w, _]| w).unwrap_or(1440.0);
    // During a followed live run the panel shows the live card even before previews arrive.
    let following_live_run = is_running && s.follow_latest;
    let showing_preview = following_live_run && s.live_preview_image.is_some();

    // 1. Top bar.
    let mut position = row()
        .key("fullscreen-controls")
        .h(36.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(18.0)
        .fill(t.p.glass)
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::NUM)
                .color(t.p.glass_ink),
        );
    if !s.follow_latest && !s.results.is_empty() {
        position = position.child(
            row()
                .key("fullscreen-new-image")
                .role("button")
                .label("Latest")
                .help("Show the newest take")
                .cursor(rune::Cursor::Pointer)
                .h(26.0)
                .px(10.0)
                .center()
                .radius(13.0)
                .hover_group()
                .hover(t.p.glass_hover)
                .focus_ring(2.0, 2.0, t.p.glass_ink)
                .child(
                    text("Latest")
                        .font(Type::LABEL)
                        .color(t.p.glass_ink)
                        .group_color(t.p.glass_hover_ink),
                )
                .on_press(show_latest),
        );
    }

    let track_width = if window_width >= 1100.0 { 100.0 } else { 60.0 };
    let mut center = row().min_w(0.0).center();
    if let Some((_, step, max_steps, _)) = &live_run {
        let frac = if *max_steps > 0 {
            (*step as f32 / *max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut label = if *max_steps > 0 {
            format!("{step} / {max_steps}")
        } else {
            "Developing".to_string()
        };
        if s.queue.len() > 1 {
            label.push_str(&format!(" · {} queued", s.queue.len() - 1));
        }
        center = center.child(
            row()
                .key("fullscreen-live-step")
                .role("button")
                .label("Show the live run")
                .cursor(rune::Cursor::Pointer)
                .h(36.0)
                .pl(12.0)
                .pr(4.0)
                .gap(8.0)
                .center_y()
                .radius(18.0)
                .fill(t.p.glass)
                .on_press(|s: &mut StudioApp| s.follow_latest = true)
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.live))
                .child(
                    row()
                        .key("fullscreen-progress-track")
                        .child(ui::progress(frac, track_width, t)),
                )
                .child(text(label).font(Type::NUM).color(t.p.glass_ink))
                .child(
                    ui::media_pill(
                        &icons::STOP,
                        "Stop",
                        false,
                        false,
                        t,
                        StudioApp::stop_runs,
                    )
                    .key("fullscreen-stop"),
                ),
        );
    }

    let info_toggle = ui::icon_button(
        &icons::INFO,
        if s.viewer_info_open {
            "Hide details (I)"
        } else {
            "Show details (I)"
        },
        s.viewer_info_open,
        false,
        t,
        |s: &mut StudioApp| {
            s.viewer_info_open = !s.viewer_info_open;
            s.save_settings();
        },
    )
    .key("fullscreen-info-toggle");
    let close_btn = ui::icon_button(
        &icons::CLOSE,
        "Close (Esc)",
        false,
        false,
        t,
        StudioApp::close_viewer,
    )
    .key("fullscreen-close");

    let tune_open = s.tune_drawer_open && s.can_open_tune_drawer();
    let top_bar = row()
        .key("fullscreen-topbar")
        .w_full()
        .h(36.0)
        .pl(chrome.leading)
        .pr(if s.viewer_info_open || tune_open {
            0.0
        } else {
            chrome.trailing
        })
        .gap(8.0)
        .center_y()
        .child(row().grow(1.0).min_w(0.0).child(position))
        .child(center)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .gap(4.0)
                .center_y()
                .child(info_toggle)
                .child(close_btn),
        );

    // 2. Artwork between the chevrons.
    let artwork = if let Some(r) = selected_res.filter(|r| r.animated && !showing_preview) {
        crate::compare::media(s, r, t, SurfaceFit::Fit)
            .key("fullscreen-artwork")
            .aspect_fit(aspect.unwrap_or(1.))
            .radius(StudioTheme::R_MD)
            .clip_rounded(StudioTheme::R_MD)
    } else if let Some(img) = active_img {
        el().key("fullscreen-artwork")
            .aspect_fit(aspect.unwrap_or(1.0))
            .radius(StudioTheme::R_MD)
            .clip_rounded(StudioTheme::R_MD)
            .fill(t.p.well)
            .pixels_fit(img.pixels(), SurfaceFit::Fit)
    } else {
        let label = selected_res.map_or_else(|| "No image selected".to_string(), |r| r.title.clone());
        col()
            .key("fullscreen-artwork")
            .center()
            .gap(8.0)
            .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
            .child(text(label).font(Type::BODY).color(t.p.muted))
    };

    let chevron = |glyph: &'static Icon, tip: &'static str, key: &'static str, disabled: bool, delta: isize| {
        let base = t
            .floating(el())
            .key(key)
            .role("button")
            .label(tip)
            .size(40.0, 40.0)
            .radius(20.0)
            .center()
            .child(icon(glyph, 18.0).color(t.p.ink));
        if disabled {
            base.opacity(0.0).disabled(true).a11y_hidden()
        } else {
            base.help(tip.to_string())
                .cursor(rune::Cursor::Pointer)
                .hover(t.p.hover)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_press(move |s: &mut StudioApp| step_fullscreen_result(s, delta))
        }
    };

    let artwork_row = row()
        .key("fullscreen-artwork-row")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .center_y()
        .child(chevron(&icons::CHEVRON_LEFT, "Previous image", "fullscreen-prev", prev_disabled, -1))
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .center()
                .child(artwork),
        )
        .child(chevron(&icons::CHEVRON_RIGHT, "Next image", "fullscreen-next", next_disabled, 1));

    // The stage is what the modal focuses when it opens or loses its focused control, so
    // focus never falls into the prompt field and single-letter shortcuts keep working.
    let mut stage = col()
        .key("fullscreen-stage")
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .px(20.0)
        .pt(14.0)
        .pb(20.0)
        .gap(14.0)
        .child(top_bar)
        .child(artwork_row);

    // 3. Clip transport, under the artwork and above the composer.
    if let Some(r) = selected_res.filter(|r| r.animated && !showing_preview) {
        stage = stage.child(
            row()
                .key("fullscreen-transport")
                .w_full()
                .center()
                .gap(10.0)
                .child(s.transport(vec![r.id.clone()], t)),
        );
    }

    // 4. The composer, in the column's flow so it never covers the artwork.
    if let Some(card) = composer {
        stage = stage.child(
            row().w_full().center().child(
                el().w_full()
                    .max_w(760.0)
                    .on_press(|_: &mut StudioApp| {})
                    .child(card),
            ),
        );
    }

    // Narrow windows keep the details in a slimmer column. While the Tune drawer is open it
    // occupies that right-hand slot so the stage and composer stay unobstructed.
    let info_width = if window_width >= 1100.0 { 360.0 } else { 300.0 };
    let info = if !s.viewer_info_open || tune_open {
        None
    } else if following_live_run {
        live_run
            .as_ref()
            .map(|(pid, step, max_steps, started)| {
                build_live_card(s, t, pid, *step, *max_steps, *started, info_width)
            })
    } else {
        selected_res.map(|res| build_info_column(s, t, res, info_width))
    };

    let mut body = row().w_full().h_full().min_h(0.0).child(stage);
    if tune_open {
        body = body.pr(crate::controls::TUNE_DRAWER_WIDTH);
    } else if let Some(info) = info {
        body = body.child(info);
    }

    let mut viewer = el()
        .key("fullscreen-viewer")
        .role("dialog")
        .label("Image detail")
        // Modal, so presses and Tab cannot reach the feed underneath. Esc goes through the
        // app's one overlay order, so whatever sits on top closes first.
        .on_key(|s: &mut StudioApp, ev, _| {
            if s.typing() || s.transient_open() || s.compare_view.is_some() {
                return false;
            }
            match ev.key {
                rune::Key::Left => {
                    step_fullscreen_result(s, -1);
                    true
                }
                rune::Key::Right => {
                    step_fullscreen_result(s, 1);
                    true
                }
                _ => false,
            }
        })
        .modal_tx(false, |s: &mut StudioApp, _: &mut Tx| {
            s.dismiss_top_overlay();
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.p.canvas)
        .child(body);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    layer.push(viewer);
}

fn panel(t: &StudioTheme, width: f32) -> El {
    col()
        .key("fullscreen-info")
        .w(width)
        .h_full()
        .min_h(0.)
        .padding(20.)
        .pt(64.)
        .gap(16.)
        .fill(t.p.raised)
}

/// The elapsed label on the live card. "Starting" shows only before the first step.
pub(crate) fn live_elapsed_label(clock: f64, started_at: f64, step: u32) -> String {
    if started_at > 0.0 && clock - started_at > 0.05 {
        format!("{:.0} s", clock - started_at)
    } else if step == 0 {
        "Starting".to_string()
    } else {
        String::new()
    }
}

/// The info panel during a followed live run: what is running and how far along it is.
fn build_live_card(
    s: &StudioApp,
    t: &StudioTheme,
    prompt_id: &str,
    step: u32,
    max_steps: u32,
    started_at: f64,
    width: f32,
) -> El {
    let job = s.queue.iter().find(|j| j.prompt_id == prompt_id);
    let frac = if max_steps > 0 {
        (step as f32 / max_steps as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let elapsed = live_elapsed_label(s.clock, started_at, step);
    let mut card = col().key("fullscreen-live-card").gap(12.).child(
        row()
            .gap(8.)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.live))
            .child(
                text(job.map_or_else(|| "Running".to_string(), |j| j.workflow_name.clone()))
                    .font(Type::LABEL)
                    .color(t.p.ink)
                    .truncate()
                    .grow(1.),
            ),
    );
    if let Some(summary) = job.map(|j| j.summary.clone()).filter(|v| !v.is_empty()) {
        card = card.child(
            text(summary)
                .font(TextStyle::new(15., 400.).lh(23.))
                .color(t.p.muted)
                .wrap(),
        );
    }
    let progress_width = width - 40.;
    card = card
        .child(ui::progress(frac, progress_width, t))
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(
                    text(if max_steps > 0 {
                        format!("Step {step} of {max_steps}")
                    } else {
                        "Developing".to_string()
                    })
                    .font(Type::NUM)
                    .color(t.p.ink),
                )
                .child(spacer())
                .child(text(elapsed).font(Type::NUM).color(t.p.faint)),
        )
        .child(
            ui::button(
                "Stop",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                false,
                t,
                StudioApp::stop_runs,
            )
            .key("fullscreen-live-stop"),
        );
    panel(t, width).child(card)
}

fn build_info_column(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, width: f32) -> El {
    use ui::{ButtonSize::*, ButtonVariant::*};
    let mut body = col().grow(1.).min_h(0.).gap(18.).scroll(ScrollSpec {
        stick_bottom: false,
    });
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

    // 1. Header: what made it, when, and the two quiet take actions.
    let mut header = row().w_full().gap(8.).center_y();
    if r.action.needs_source() {
        header = header.child(ui::action_badge(r.action, t))
    }
    let fav = r.id.clone();
    header = header
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(2.)
                .child(
                    text(r.workflow.clone())
                        .font(Type::LABEL)
                        .color(t.p.ink)
                        .truncate(),
                )
                .child(text(age).font(Type::SMALL).color(t.p.faint)),
        )
        .child(
            ui::icon_button(
                if s.favorites.contains(&fav) {
                    &icons::STAR
                } else {
                    &icons::STAR_OFF
                },
                "Favorite (S)",
                false,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_favorite(&fav),
            )
            .key("fullscreen-fav"),
        );
    if s.can_delete_result(r) {
        let id = r.id.clone();
        header = header.child(
            row()
                .key("fullscreen-delete")
                .role("button")
                .label("Delete")
                .help("Delete".to_string())
                .size(32., 32.)
                .center()
                .radius(8.)
                .cursor(rune::Cursor::Pointer)
                .hover_group()
                .hover(t.p.danger_bg)
                .focus_ring(2., 2., t.p.accent_text)
                .child(
                    icon(&icons::TRASH, 16.)
                        .color(t.p.muted)
                        .group_color(t.p.danger),
                )
                .on_press(move |s: &mut StudioApp| s.delete_confirm_id = Some(id.clone())),
        )
    }
    body = body.child(header);

    // 2. Rerun and Compare.
    let id = r.id.clone();
    let toggle = id.clone();
    body = body.child(
        row()
            .w_full()
            .gap(8.)
            .child(
                ui::button(
                    "Rerun",
                    Secondary,
                    Md,
                    r.prompt.is_empty(),
                    t,
                    move |s: &mut StudioApp| s.rerun(&id),
                )
                .key("fullscreen-rerun")
                .grow(1.),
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
                .key("fullscreen-compare")
                .grow(1.),
            ),
    );

    // 3. Prompt, with Copy and Use beside its label.
    let prompt = prompt_text(&r.prompt);
    if !prompt.is_empty() {
        let id = r.id.clone();
        let copied = prompt.to_string();
        body = body.child(
            col()
                .gap(6.)
                .child(
                    row()
                        .w_full()
                        .gap(2.)
                        .center_y()
                        .child(ui::section_label("Prompt", t))
                        .child(spacer())
                        .child(
                            ui::button("Copy", Ghost, Sm, false, t, |_: &mut StudioApp| {})
                                .key("fullscreen-copy-text")
                                .on_press_tx(move |s: &mut StudioApp, tx| {
                                    tx.copy(copied.clone());
                                    s.push_toast(
                                        crate::state::NoticeTone::Success,
                                        "Copied the prompt.",
                                        None,
                                    );
                                }),
                        )
                        .child(
                            ui::button("Use", Ghost, Sm, false, t, move |s: &mut StudioApp| {
                                s.reuse_result_prompt(&id)
                            })
                            .help("Put this prompt in the prompt bar".to_string())
                            .key("fullscreen-copy-prompt"),
                        ),
                )
                .child(
                    text(prompt)
                        .font(TextStyle::new(15., 400.).lh(23.))
                        .color(t.p.ink)
                        .wrap(),
                ),
        )
    }

    // 4. Avoid.
    if let Some((_, _, neg)) = negative_prompt_text(&r.prompt).filter(|(_, _, v)| !v.is_empty()) {
        body = body.child(
            col()
                .gap(6.)
                .child(ui::section_label("Avoid", t))
                .child(text(neg).font(Type::SMALL).color(t.p.muted).wrap()),
        )
    }

    // 5. Lineage.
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
                        .cursor(rune::Cursor::Pointer)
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
                        .cursor(rune::Cursor::Pointer)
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

    // 6. Parameters. Prompt and Avoid show above; the action is the badge, so its raw id
    // never shows here.
    let params = rune::memo(
        "viewer-take-params",
        (&r.id, s.takes_revision, t.dark),
        || {
            let mut params = col().gap(6.).child(ui::section_label("Settings", t));
            for (k, v) in take_params(r) {
                if matches!(k.as_str(), "Prompt" | "Avoid" | "Action") {
                    continue;
                }
                let is_seed = k == "Seed";
                let mut line = row()
                    .center_y()
                    .gap(6.)
                    .min_h(24.)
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
    body = body.child(params);

    // 7. Quiet footer.
    let id = r.id.clone();
    let reuse = id.clone();
    let footer = row()
        .w_full()
        .gap(4.)
        .center_y()
        .child(
            ui::button(
                "Open in graph",
                Ghost,
                Sm,
                r.prompt.is_empty(),
                t,
                |_: &mut StudioApp| {},
            )
            .key("fullscreen-graph")
            .on_press_tx(move |s: &mut StudioApp, _| {
                s.close_viewer();
                s.open_result_in_graph(&id)
            }),
        )
        .child(spacer())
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
        );
    panel(t, width).child(body).child(footer)
}
