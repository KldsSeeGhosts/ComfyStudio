//! The app shell: a nearly empty title strip over one continuous canvas, a 56 px icon rail
//! on the leading edge, and the workflow switcher as a floating panel anchored to the
//! strip. No tabs, no toggle row, no hard frames; the rail and strip share the canvas
//! colour so nothing reads as chrome until the pointer asks for it.

use crate::brand;
use crate::icons;
use crate::state::{ActiveRunPhase, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, TITLEBAR_HEIGHT, Type};
use crate::ui::{self, ButtonSize, ButtonVariant};
use comfy_core::types::ConnectionState;
use comfy_core::workflows::has_unsaved_edits;
use rune::{ChromeInsets, Color, Cursor, El, ScrollSpec, Shape, col, el, icon, memo, row, spacer, text};
use rune_kit::{Placement, Popover, scrim};

/// Width of the left icon rail.
pub const RAIL_WIDTH: f32 = 56.0;
/// Width of the floating workflow switcher.
const SWITCHER_WIDTH: f32 = 320.0;

/// The title strip: the boat mark and pixel wordmark on the leading edge, the current
/// workflow as a quiet centred button, and the mode switch plus activity dot trailing.
/// The strip is transparent over the canvas and carries no border.
pub fn build_topbar(
    s: &StudioApp,
    t: &StudioTheme,
    chrome: ChromeInsets,
    layer: &mut Vec<El>,
) -> El {
    let p = &t.p;
    let lead_pad = chrome.leading.max(12.0);
    let trail_pad = chrome.trailing.max(8.0);
    let compact = memo::layout_with("topbar", |[_, _, w, _]| w < 1180.0).unwrap_or(false);

    let leading_content = row()
        .h_full()
        .center_y()
        .gap(8.0)
        .pl(lead_pad)
        .child(boat_mark(t))
        .child(
            text("Comfy Studio")
                .font(Type::PX_WORDMARK)
                .color(p.ink),
        );

    // Centre: the current workflow opens the switcher. A brass dot flags unsaved edits.
    let wf_name = s
        .active_workflow()
        .map(|w| w.name.clone())
        .unwrap_or_else(|| "No workflow".to_string());
    let dirty = s.active_workflow().map(has_unsaved_edits).unwrap_or(false);
    let wf_button = row()
        .key("sidebar-toggle")
        .role("button")
        .label("Workflows")
        .help("Open the workflow switcher (Ctrl+B)".to_string())
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .hover(p.ink.alpha(0.06))
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 1.0, p.coral)
        .on_press(|s: &mut StudioApp| s.sidebar.toggle())
        .child(
            text(wf_name)
                .font(Type::LABEL)
                .color(p.ink)
                .truncate()
                .max_w(if compact { 130.0 } else { 220.0 }),
        )
        .child(icon(&icons::CHEVRON_DOWN, 11.0).color(p.faint));
    let wf_button = if dirty {
        wf_button.child(el().size(6.0, 6.0).radius(3.0).fill(p.brass))
    } else {
        wf_button
    };

    let mode_switch = (s.page == Page::Studio).then(|| build_mode_switch(s, t, compact));

    let mut trailing_content = row()
        .h_full()
        .center_y()
        .justify_end()
        .gap(8.0)
        .pr(trail_pad);
    if let Some(switch) = mode_switch {
        trailing_content = trailing_content.child(switch);
    }
    trailing_content = trailing_content.child(build_activity_capsule(s, t, layer));

    let leading = row()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center_y()
        .child(leading_content);
    let trailing = row()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center_y()
        .justify_end()
        .child(trailing_content);

    row()
        .key("topbar")
        .instant_changes()
        .window_drag()
        .w_full()
        .h(TITLEBAR_HEIGHT)
        .center_y()
        .child(leading)
        .child(wf_button)
        .child(trailing)
}

/// The App mode / Node graph segmented control, Studio page only.
fn build_mode_switch(s: &StudioApp, t: &StudioTheme, compact: bool) -> El {
    let p = &t.p;
    row()
        .key("workspace-mode-switch")
        .h(28.0)
        .padding(3.0)
        .gap(2.0)
        .radius(9.0)
        .fill(p.card)
        .border(1.0, p.line)
        .center_y()
        .child(mode_seg(
            if compact { "App" } else { "App mode" },
            s.workspace_mode == WorkspaceMode::App,
            t,
            |s| s.workspace_mode = WorkspaceMode::App,
        ))
        .child(mode_seg(
            if compact { "Graph" } else { "Node graph" },
            s.workspace_mode == WorkspaceMode::Graph,
            t,
            |s| s.workspace_mode = WorkspaceMode::Graph,
        ))
}

fn mode_seg(
    label: &'static str,
    active: bool,
    t: &StudioTheme,
    on_press: fn(&mut StudioApp),
) -> El {
    let p = &t.p;
    row()
        .role("button")
        .label(label)
        .h(20.0)
        .px(9.0)
        .radius(6.0)
        .center()
        .cursor(Cursor::Pointer)
        .fill(if active { p.ink.alpha(0.09) } else { Color::TRANSPARENT })
        .hover(if active {
            p.ink.alpha(0.09)
        } else {
            p.ink.alpha(0.05)
        })
        .on_press(on_press)
        .child(
            text(label)
                .font(Type::SMALL)
                .color(if active { p.ink } else { p.muted }),
        )
}

/// The left icon rail: page buttons up top, palette, theme and settings at the bottom.
/// Same colour as the canvas, no border; the active page gets a `card` pill, an ink icon
/// and a 3 px coral bar on its leading edge.
pub fn build_rail(s: &StudioApp, t: &StudioTheme) -> El {
    let pages: [(Page, &str, &rune::Icon); 5] = [
        (Page::Studio, "Create", &crate::pixel_icons::COMPOSE),
        (Page::Gallery, "Gallery", &icons::GALLERY),
        (Page::Workflows, "Workflows", &icons::WORKFLOWS),
        (Page::Manager, "Models", &icons::GRID),
        (Page::Server, "Server", &crate::pixel_icons::MONITOR),
    ];

    let mut rail = col().w_full().pt(10.0).items_center().gap(4.0);
    for (page, label, glyph) in pages {
        rail = rail.child(rail_button(
            glyph,
            label,
            s.page == page,
            t,
            move |s: &mut StudioApp| s.page = page,
        ));
    }

    rail = rail.child(spacer());

    rail = rail
        .child(
            rail_button(
                &icons::SEARCH,
                "Command palette",
                s.palette_open,
                t,
                |s: &mut StudioApp| s.palette_open = true,
            )
            .key("toolbar-palette"),
        )
        .child(
            rail_button(
                if t.dark { &icons::SUN } else { &icons::MOON },
                "Toggle appearance",
                false,
                t,
                |s: &mut StudioApp| {
                    s.appearance = match s.appearance {
                        crate::theme::AppearanceMode::Dark => crate::theme::AppearanceMode::Light,
                        _ => crate::theme::AppearanceMode::Dark,
                    };
                    s.save_settings();
                },
            )
            .key("toolbar-theme"),
        )
        .child(
            rail_button(&icons::SETTINGS, "Settings", s.settings_open, t, |s: &mut StudioApp| {
                s.settings_open = true
            })
            .key("toolbar-settings"),
        )
        .child(el().h(10.0));

    rail.w(RAIL_WIDTH).h_full().min_h(0.0)
}

/// One 40 px rounded icon button in the rail. `active` draws the `card` pill, ink icon and
/// coral leading bar.
fn rail_button(
    glyph: &'static rune::Icon,
    label: &'static str,
    active: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut StudioApp) + 'static,
) -> El {
    let p = &t.p;
    let fg = if active { p.ink } else { p.faint };
    let bg = if active { p.card } else { Color::TRANSPARENT };

    row()
        .key(format!("top-tab-{label}"))
        .role("button")
        .label(label)
        .help(label.to_string())
        .w_full()
        .h(40.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 1.0, p.coral)
        .on_press(on_press)
        .child(
            el().w(3.0)
                .h(18.0)
                .radius(2.0)
                .fill(if active { p.coral } else { Color::TRANSPARENT }),
        )
        .child(
            row()
                .size(36.0, 36.0)
                .ml(4.0)
                .center()
                .radius(10.0)
                .fill(bg)
                .hover(if active { bg } else { p.ink.alpha(0.07) })
                .child(icon(glyph, 17.0).color(fg)),
        )
}

fn boat_mark(t: &StudioTheme) -> El {
    let p = &t.p;
    let dark = t.dark;
    let shape_el = memo("brand-boat-mark", dark, move || {
        let rgba = brand::pixels(dark);
        let cell = 22.0 / brand::SIZE as f32;
        let mut shape = Shape::new();
        for y in 0..brand::SIZE {
            let mut x = 0;
            while x < brand::SIZE {
                let idx = (y * brand::SIZE + x) * 4;
                let a = rgba[idx + 3];
                if a == 0 {
                    x += 1;
                    continue;
                }
                let rgb = [rgba[idx], rgba[idx + 1], rgba[idx + 2]];
                let mut x_end = x + 1;
                while x_end < brand::SIZE {
                    let nidx = (y * brand::SIZE + x_end) * 4;
                    if rgba[nidx + 3] == 0
                        || [rgba[nidx], rgba[nidx + 1], rgba[nidx + 2]] != rgb
                    {
                        break;
                    }
                    x_end += 1;
                }
                let x0 = x as f32 * cell;
                let y0 = y as f32 * cell;
                let x1 = x_end as f32 * cell;
                let y1 = (y + 1) as f32 * cell;
                shape = shape.fill(
                    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
                    Color {
                        r: rgb[0] as f32 / 255.0,
                        g: rgb[1] as f32 / 255.0,
                        b: rgb[2] as f32 / 255.0,
                        a: 1.0,
                    },
                );
                x = x_end;
            }
        }
        el().size(22.0, 22.0).shape(shape).a11y_hidden()
    });

    el().size(22.0, 22.0)
        .radius(6.0)
        .clip_rounded(6.0)
        .child(shape_el)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(6.0)
                .border(1.0, p.line)
                .a11y_hidden(),
        )
}

/// The workflow switcher: the old sidebar content as a floating panel anchored under the
/// title-strip workflow button. Esc, an outside press or a pick closes it.
pub fn build_sidebar_overlay(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    if !s.sidebar.is_open() {
        return None;
    }
    let panel = t
        .floating(build_sidebar(s, t).radius(StudioTheme::R_MD).clip_rounded(StudioTheme::R_MD))
        .anchored("sidebar-toggle", rune::Side::Bottom, rune::Align::Center, 6.0);

    Some(
        el().key("sidebar-drawer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(scrim("sidebar-scrim", |s: &mut StudioApp| {
                s.sidebar.set_open(false)
            }))
            .child(panel),
    )
}

/// The switcher panel body: the workflow list, the `+` new tab and the server card.
fn build_sidebar(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;

    let wf_header = row()
        .w_full()
        .px(14.0)
        .pt(12.0)
        .pb(8.0)
        .center_y()
        .gap(8.0)
        .child(ui::section_label("Workflows", t))
        .child(
            text(format!("{}", s.workflows.len()))
                .font(Type::SMALL)
                .color(p.faint),
        )
        .child(spacer())
        .child(
            row()
                .key("new-workflow-tab")
                .role("button")
                .label("New workflow tab")
                .size(24.0, 24.0)
                .radius(7.0)
                .center()
                .hover(p.ink.alpha(0.07))
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.new_workflow_tab())
                .child(icon(&icons::PLUS, 13.0).color(p.muted)),
        );

    let mut wf_list = col()
        .key("workflow-tabs-bar")
        .w_full()
        .px(8.0)
        .gap(2.0);
    let many_tabs = s.workflows.len() > 1;
    for wf in &s.workflows {
        let id = wf.id.clone();
        let selected = s.active_workflow_id == wf.id && s.page == Page::Studio;
        let dirty = has_unsaved_edits(wf);
        let source_label = wf.source.label();
        let name_for_rename = wf.name.clone();
        let id_for_rename = id.clone();
        let id_for_close = id.clone();

        let mut wf_row = row()
            .key(format!("sb-wf-{}", wf.id))
            .role("button")
            .label(wf.name.clone())
            .w_full()
            .h(34.0)
            .pr(8.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .fill(if selected {
                p.ink.alpha(0.07)
            } else {
                Color::TRANSPARENT
            })
            .hover(if selected {
                p.ink.alpha(0.07)
            } else {
                p.ink.alpha(0.05)
            })
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut StudioApp| {
                s.select_workflow(&id);
                s.page = Page::Studio;
                s.sidebar.set_open(false);
            })
            .child(
                el().w(3.0)
                    .h(18.0)
                    .radius(2.0)
                    .fill(if selected { p.coral } else { Color::TRANSPARENT }),
            )
            .child(
                icon(&icons::WORKFLOWS, 14.0).color(if selected { p.ink } else { p.muted }),
            )
            .child(
                text(wf.name.clone())
                    .font(Type::LABEL)
                    .color(if selected { p.ink } else { p.muted })
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );

        if dirty {
            wf_row = wf_row.child(el().size(6.0, 6.0).radius(3.0).fill(p.brass));
        }

        if selected {
            wf_row = wf_row
                .child(
                    row()
                        .key(format!("sb-wf-ren-{}", id_for_rename))
                        .role("button")
                        .label("Rename workflow")
                        .size(20.0, 20.0)
                        .radius(6.0)
                        .center()
                        .hover(p.ink.alpha(0.08))
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| {
                            s.rename_tab_id = Some(id_for_rename.clone());
                            s.rename_tab_input.replace_text(&name_for_rename);
                        })
                        .child(icon(&crate::pixel_icons::PENCIL, 11.0).color(p.muted)),
                )
                .child(if many_tabs {
                    row()
                        .key(format!("sb-wf-close-{}", id_for_close))
                        .role("button")
                        .label("Close workflow tab")
                        .size(20.0, 20.0)
                        .radius(6.0)
                        .center()
                        .hover(p.ink.alpha(0.08))
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| s.close_tab(&id_for_close))
                        .child(icon(&crate::pixel_icons::CLOSE, 10.0).color(p.muted))
                } else {
                    el().size(0.0, 0.0)
                });
        } else {
            wf_row = wf_row.child(
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(6.0)
                    .fill(p.card)
                    .border(1.0, p.line)
                    .child(text(source_label).font(Type::SMALL).color(p.faint)),
            );
        }

        wf_list = wf_list.child(wf_row);
    }

    let scroll_body = el()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_h(320.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().pb(6.0).child(wf_list));

    col()
        .key("sidebar")
        .w(SWITCHER_WIDTH)
        .fill(p.card)
        .child(wf_header)
        .child(scroll_body)
        .child(server_card(s, t))
}

/// The server status row at the foot of the switcher: connection dot, profile name and a
/// Start button when the service can be launched.
fn server_card(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;

    let conn_dot_color = if s.demo_mode {
        p.brass
    } else {
        match s.connection {
            ConnectionState::Connected => p.sea,
            ConnectionState::Connecting => p.coral,
            ConnectionState::Denied | ConnectionState::Disconnected => p.danger,
        }
    };
    let server_title = if s.profile.name.trim().is_empty() {
        "ComfyUI server".to_string()
    } else {
        s.profile.name.clone()
    };
    let status_line = if s.demo_mode {
        if let Some(dev) = s.stats.as_ref().and_then(|st| st.devices.first()) {
            let used_gb = dev.vram_total.saturating_sub(dev.vram_free) as f64 / (1u64 << 30) as f64;
            let tot_gb = dev.vram_total as f64 / (1u64 << 30) as f64;
            format!("{used_gb:.1} / {tot_gb:.0} GB VRAM")
        } else {
            "Simulated".into()
        }
    } else {
        match s.connection {
            ConnectionState::Connected => {
                if let Some(dev) = s.stats.as_ref().and_then(|st| st.devices.first()) {
                    let used_gb =
                        dev.vram_total.saturating_sub(dev.vram_free) as f64 / (1u64 << 30) as f64;
                    let tot_gb = dev.vram_total as f64 / (1u64 << 30) as f64;
                    format!("Connected, {used_gb:.1} / {tot_gb:.0} GB")
                } else {
                    "Connected".into()
                }
            }
            _ if s.is_starting() => "Starting ComfyUI...".into(),
            ConnectionState::Connecting => "Connecting...".into(),
            ConnectionState::Denied => "Auth denied".into(),
            ConnectionState::Disconnected => "Offline".into(),
        }
    };

    let can_start_service = !s.demo_mode
        && !s.is_starting()
        && s.connection == ConnectionState::Disconnected
        && !s.profile_ssh_edit.text.trim().is_empty()
        && !s.profile_service_edit.text.trim().is_empty();

    let mut title_row = row().w_full().center_y().gap(8.0).child(
        text(server_title)
            .font(Type::LABEL)
            .color(p.ink)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if s.demo_mode {
        title_row = title_row.child(ui::badge("Demo", ui::BadgeTone::Warn, t));
    }

    let mut card_inner = col()
        .key("sidebar-server-card")
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(6.0)
        .radius(StudioTheme::R_SM)
        .fill(p.card)
        .border(1.0, p.line)
        .child(
            row()
                .role("button")
                .label("Server status")
                .w_full()
                .gap(9.0)
                .radius(6.0)
                .hover(p.ink.alpha(0.05))
                .cursor(Cursor::Pointer)
                .center_y()
                .on_press(|s: &mut StudioApp| {
                    s.page = Page::Server;
                    s.sidebar.set_open(false);
                })
                .child(el().size(7.0, 7.0).radius(4.0).fill(conn_dot_color))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(title_row)
                        .child(text(status_line).font(Type::SMALL).color(p.muted)),
                ),
        );

    if can_start_service {
        card_inner = card_inner.child(
            ui::button(
                "Start ComfyUI",
                ButtonVariant::Primary,
                ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| s.trigger_service_action("start"),
            )
            .key("sidebar-start-comfyui-btn"),
        );
    }

    col().w_full().padding(8.0).child(card_inner)
}

/// The activity chip in the title strip. Idle: a small sea dot only. Live: a coral dot,
/// the step count in pixel type and the queue count. Offline: a danger dot and "Offline".
/// Pressing it opens the queue popover.
fn build_activity_capsule(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let p = &t.p;
    let k = &t.kit;
    let offline = !s.demo_mode && s.connection == ConnectionState::Disconnected;
    let starting = s.is_starting();
    let can_start = offline
        && !starting
        && !s.profile_ssh_edit.text.trim().is_empty()
        && !s.profile_service_edit.text.trim().is_empty();

    let (status_label, dot_color, show_text) = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => (format!("{step}/{max_steps}"), p.coral, true),
        _ if starting => ("Starting".to_string(), p.brass, true),
        _ if offline => ("Offline".to_string(), p.danger, true),
        ActiveRunPhase::Done { .. } => (String::new(), p.sea, false),
        ActiveRunPhase::Failed { .. } => ("Failed".to_string(), p.danger, true),
        ActiveRunPhase::Stopped => ("Stopped".to_string(), p.brass, true),
        ActiveRunPhase::Idle => (String::new(), p.sea, false),
    };

    let live = matches!(&s.run_phase, ActiveRunPhase::Running { .. });
    let label_color = if live {
        p.coral
    } else if offline || matches!(&s.run_phase, ActiveRunPhase::Failed { .. }) {
        p.danger
    } else {
        p.muted
    };

    let mut trigger_inner = row()
        .key("activity-capsule")
        .role("button")
        .label("Execution activity and queue")
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(14.0)
        .hover(p.ink.alpha(0.06))
        .cursor(Cursor::Pointer)
        .on_press(|s: &mut StudioApp| s.queue_popover_open = !s.queue_popover_open)
        .child(el().size(7.0, 7.0).radius(4.0).fill(dot_color));

    if show_text && !status_label.is_empty() {
        trigger_inner = trigger_inner.child(
            text(status_label).font(Type::PX).color(label_color),
        );
    }

    if !s.queue.is_empty() {
        trigger_inner = trigger_inner.child(
            row()
                .px(6.0)
                .py(1.0)
                .radius(7.0)
                .fill(p.card)
                .border(1.0, p.line)
                .child(
                    text(format!("{}", s.queue.len()))
                        .font(Type::PX)
                        .color(p.brass),
                ),
        );
    }

    let mut trigger = trigger_inner;
    if can_start {
        trigger = row()
            .center_y()
            .gap(6.0)
            .child(trigger)
            .child(ui::button(
                "Start",
                ButtonVariant::Primary,
                ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| s.trigger_service_action("start"),
            ));
    }

    let mut pop_body = col().w(300.0).gap(8.0);
    if let ActiveRunPhase::Running {
        step, max_steps, ..
    } = &s.run_phase
    {
        let frac = (*step as f32 / (*max_steps).max(1) as f32).clamp(0.0, 1.0);
        pop_body = pop_body.child(progress_bar(frac, t));
    }
    if let ActiveRunPhase::Failed { message } = &s.run_phase {
        if !message.is_empty() {
            pop_body = pop_body.child(
                text(message.clone())
                    .font(Type::SMALL)
                    .color(p.danger)
                    .wrap(),
            );
        }
    }
    if s.queue.is_empty() {
        pop_body = pop_body.child(
            text("No pending runs in the queue.")
                .font(Type::SMALL)
                .color(p.muted),
        );
    } else {
        let mut jobs = col().w_full().gap(8.0);
        for (idx, job) in s.queue.iter().enumerate() {
            let summary = if job.summary.is_empty() {
                job.workflow_name.clone()
            } else {
                job.summary.chars().take(48).collect()
            };
            let pid = job.prompt_id.clone();
            let running = job.running;
            let mut job_row = row()
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(9.0)
                .radius(8.0)
                .fill(if running { p.coral_bg } else { p.card })
                .center_y()
                .child(
                    el().size(6.0, 6.0)
                        .radius(3.0)
                        .fill(if running { p.coral } else { p.brass }),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(summary).font(Type::SMALL).color(p.ink))
                        .child(
                            text(if running {
                                format!("Running, position {idx} in queue")
                            } else {
                                job.workflow_name.clone()
                            })
                            .font(Type::SMALL)
                            .color(p.faint),
                        ),
                );
            if !running {
                job_row = job_row.child(
                    row()
                        .role("button")
                        .label(format!("Cancel {pid}"))
                        .size(20.0, 20.0)
                        .radius(6.0)
                        .center()
                        .hover(p.ink.alpha(0.08))
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| s.cancel_queue_job(&pid))
                        .child(icon(&crate::pixel_icons::CLOSE, 10.0).color(p.muted)),
                );
            }
            jobs = jobs.child(job_row.border(1.0, p.line));
        }
        pop_body = pop_body.child(
            el().w_full()
                .shrink()
                .min_h(0.0)
                .max_h(280.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(jobs),
        );
        pop_body = pop_body.child(
            row()
                .w_full()
                .gap(6.0)
                .pt(2.0)
                .child(ui::button(
                    "Stop current",
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.stop_current_job();
                        s.queue_popover_open = false;
                    },
                ))
                .child(ui::button(
                    "Clear queue",
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.clear_queued_jobs();
                        s.queue_popover_open = false;
                    },
                ))
                .child(spacer())
                .child(ui::button(
                    "Stop all",
                    ButtonVariant::Danger,
                    ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.stop_runs();
                        s.queue_popover_open = false;
                    },
                )),
        );
    }

    Popover::new("queue-popover")
        .trigger(trigger)
        .title("Execution queue")
        .placement(Placement::Bottom)
        .open(s.queue_popover_open)
        .on_close(|s: &mut StudioApp| s.queue_popover_open = false)
        .child(pop_body)
        .build(k, layer)
}

/// A thin progress bar for the queue popover: `deep` track, coral fill.
fn progress_bar(frac: f32, t: &StudioTheme) -> El {
    let p = &t.p;
    row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(p.deep)
        .clip_rounded(3.0)
        .child(
            el().w_frac(frac.clamp(0.02, 1.0))
                .h_full()
                .radius(3.0)
                .fill(p.coral),
        )
        .child(spacer())
}
