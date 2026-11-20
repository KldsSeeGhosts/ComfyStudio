use crate::brand;
use crate::icons;
use crate::state::{ActiveRunPhase, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, TITLEBAR_HEIGHT, Type};
use crate::ui::{self, ButtonSize, ButtonVariant};
use comfy_core::types::ConnectionState;
use comfy_core::workflows::has_unsaved_edits;
use rune::{
    ChromeInsets, Color, Cursor, El, ScrollSpec, Shape, col, el, icon, memo, row, spacer, text,
};
use rune_kit::{Placement, Popover, scrim};

pub const SIDEBAR_WIDTH: f32 = 236.0;
const SEA_HEIGHT: f32 = 27.0;
const SEA_CELL: f32 = 3.0;
/// Below this width the wordmark hides, the switch moves to the leading group and the
/// activity chip shortens its step label so the centred tabs keep clear of both sides.
const COMPACT_BELOW: f32 = 1420.0;

pub fn build_topbar(
    s: &StudioApp,
    t: &StudioTheme,
    chrome: ChromeInsets,
    layer: &mut Vec<El>,
) -> El {
    let p = &t.p;
    let lead_pad = chrome.leading.max(10.0);
    let trail_pad = chrome.trailing.max(10.0);
    let compact = memo::layout_with("topbar", |[_, _, w, _]| w < COMPACT_BELOW).unwrap_or(false);

    let sidebar_btn = ui::icon_button(
        &icons::SIDEBAR,
        if s.sidebar.is_open() {
            "Hide sidebar"
        } else {
            "Show sidebar"
        },
        s.sidebar.is_open(),
        false,
        t,
        |s: &mut StudioApp| s.sidebar.toggle(),
    )
    .key("sidebar-toggle");

    let mode_switch = (s.page == Page::Studio).then(|| {
        t.outlined(
            row()
                .key("workspace-mode-switch")
                .h(26.0)
                .padding(2.0)
                .gap(2.0)
                .radius(4.0)
                .fill(p.panel)
                .center_y()
                .child(mode_seg(
                    "App mode",
                    s.workspace_mode == WorkspaceMode::App,
                    compact,
                    t,
                    |s| s.workspace_mode = WorkspaceMode::App,
                ))
                .child(mode_seg(
                    "Node graph",
                    s.workspace_mode == WorkspaceMode::Graph,
                    compact,
                    t,
                    |s| s.workspace_mode = WorkspaceMode::Graph,
                )),
        )
    });

    let mut leading_content = row()
        .h_full()
        .center_y()
        .gap(8.0)
        .pl(lead_pad)
        .child(sidebar_btn);
    if !compact {
        leading_content = leading_content.child(
            row()
                .center_y()
                .gap(8.0)
                .child(boat_mark(t))
                .child(text("Comfy Studio").font(Type::PX_WORDMARK).color(p.ink)),
        );
    } else {
        leading_content = leading_content.child(boat_mark(t));
    }
    if compact && let Some(switch) = mode_switch.clone() {
        leading_content = leading_content.child(switch);
    }

    let tabs = [
        (Page::Studio, "Studio"),
        (Page::Gallery, "Gallery"),
        (Page::Workflows, "Workflows"),
        (Page::Server, "Server"),
    ];
    let mut tab_row = row().h(TITLEBAR_HEIGHT).center_y().gap(4.0);
    for (page, label) in tabs {
        let active = s.page == page;
        let tab = col()
            .key(format!("top-tab-{label}"))
            .role("tab")
            .focus_selected(active)
            .label(label)
            .h(TITLEBAR_HEIGHT)
            .px(if compact { 8.0 } else { 10.0 })
            .cursor(Cursor::Pointer)
            .hover(p.line)
            .on_press(move |s: &mut StudioApp| s.page = page)
            .child(spacer())
            .child(
                text(label)
                    .font(Type::LABEL)
                    .color(if active { p.ink } else { p.muted }),
            )
            .child(spacer())
            .child(
                el().w_full()
                    .h(2.0)
                    .fill(if active { p.coral } else { Color::TRANSPARENT }),
            );
        tab_row = tab_row.child(tab);
    }

    let mut trailing_content = row()
        .h_full()
        .center_y()
        .justify_end()
        .gap(if compact { 2.0 } else { 8.0 })
        .pr(trail_pad);
    if !compact && let Some(mode_switch) = mode_switch {
        trailing_content = trailing_content.child(mode_switch);
    }

    trailing_content = trailing_content.child(build_activity_capsule(s, t, compact, layer));
    let trailing_content = trailing_content
        .child(
            ui::icon_button(&icons::SEARCH, "Command palette", false, false, t, |s: &mut StudioApp| {
                s.palette_open = true
            })
            .key("toolbar-palette"),
        )
        .child(
            ui::icon_button(
                if t.dark { &icons::SUN } else { &icons::MOON },
                "Toggle appearance",
                false,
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
            ui::icon_button(&icons::SETTINGS, "Settings", false, false, t, |s: &mut StudioApp| {
                s.settings_open = true
            })
            .key("toolbar-settings"),
        );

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
        .fill(p.bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .center_y()
        .child(leading)
        .child(tab_row)
        .child(trailing)
}

fn mode_seg(
    label: &'static str,
    active: bool,
    compact: bool,
    t: &StudioTheme,
    on_press: fn(&mut StudioApp),
) -> El {
    let p = &t.p;
    let mut seg = row()
        .role("button")
        .label(label)
        .h(20.0)
        .px(if compact { 4.0 } else { 8.0 })
        .radius(3.0)
        .center()
        .cursor(Cursor::Pointer)
        .fill(if active { p.card } else { Color::TRANSPARENT })
        .hover(if active { p.card } else { p.line })
        .on_press(on_press)
        .child(
            text(label)
                .font(Type::PX)
                .color(if active { p.ink } else { p.muted }),
        );
    if active {
        seg = seg.border(1.0, p.coral);
    }
    seg
}

fn boat_mark(t: &StudioTheme) -> El {
    let p = &t.p;
    let dark = t.dark;
    let frame_color = p.frame;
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
        .radius(4.0)
        .clip_rounded(4.0)
        .child(shape_el)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(4.0)
                .border(1.0, frame_color)
                .a11y_hidden(),
        )
}

pub fn build_sidebar(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;

    let wf_header = row()
        .w_full()
        .px(12.0)
        .pt(10.0)
        .pb(6.0)
        .center_y()
        .gap(6.0)
        .child(ui::section_label("Workflows", t))
        .child(
            text(format!("{}", s.workflows.len()))
                .font(Type::PX)
                .color(p.faint),
        )
        .child(spacer())
        .child(
            row()
                .key("new-workflow-tab")
                .role("button")
                .label("New workflow tab")
                .size(22.0, 22.0)
                .radius(4.0)
                .center()
                .hover(p.line)
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.new_workflow_tab())
                .child(icon(&icons::PLUS, 13.0).color(p.muted)),
        );

    let mut wf_list = col()
        .key("workflow-tabs-bar")
        .w_full()
        .px(6.0)
        .gap(2.0);
    let many_tabs = s.workflows.len() > 1;
    for wf in &s.workflows {
        let id = wf.id.clone();
        let selected = s.active_workflow_id == wf.id && s.page == Page::Studio;
        let dirty = has_unsaved_edits(wf);
        let source_label = wf.source.label().to_ascii_uppercase();
        let name_for_rename = wf.name.clone();
        let id_for_rename = id.clone();
        let id_for_close = id.clone();

        let mut wf_row = row()
            .key(format!("sb-wf-{}", wf.id))
            .role("button")
            .label(wf.name.clone())
            .w_full()
            .h(32.0)
            .pr(8.0)
            .gap(7.0)
            .radius(4.0)
            .center_y()
            .fill(if selected { p.card } else { Color::TRANSPARENT })
            .hover(if selected { p.card } else { p.line })
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut StudioApp| {
                s.select_workflow(&id);
                s.page = Page::Studio;
                s.sidebar.set_open(false);
            })
            .child(
                el().w(3.0)
                    .h(20.0)
                    .fill(if selected { p.coral } else { Color::TRANSPARENT }),
            )
            .child(
                icon(&icons::WORKFLOWS, 14.0)
                    .color(if selected { p.ink } else { p.muted }),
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
            wf_row = wf_row.child(el().size(6.0, 6.0).radius(1.0).fill(p.brass));
        }

        if selected {
            wf_row = wf_row
                .child(
                    row()
                        .key(format!("sb-wf-ren-{}", id_for_rename))
                        .role("button")
                        .label("Rename workflow")
                        .size(18.0, 18.0)
                        .radius(3.0)
                        .center()
                        .hover(p.line)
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
                        .size(18.0, 18.0)
                        .radius(3.0)
                        .center()
                        .hover(p.line)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| s.close_tab(&id_for_close))
                        .child(icon(&crate::pixel_icons::CLOSE, 10.0).color(p.muted))
                } else {
                    el().size(0.0, 0.0)
                });
        } else {
            wf_row = wf_row.child(
                t.outlined(
                    row()
                        .px(4.0)
                        .py(1.0)
                        .radius(3.0)
                        .fill(p.panel)
                        .child(text(source_label).font(Type::PX).color(p.faint)),
                ),
            );
        }

        wf_list = wf_list.child(wf_row);
    }

    // RECENT thumbnails grid (last 6 results as 28 px pixel-framed tiles)
    let mut recent_grid = row().w_full().px(12.0).gap(6.0).wrap();
    for res in s.results.iter().take(6) {
        let rid = res.id.clone();
        let is_sel = s.selected_result_id.as_deref() == Some(res.id.as_str());
        let thumb_inner = if let Some(img) = s.result_images.get(&res.id) {
            el().size(28.0, 28.0)
                .radius(4.0)
                .clip_rounded(4.0)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
        } else {
            el().size(28.0, 28.0)
                .radius(4.0)
                .fill(p.deep)
                .center()
                .child(icon(&icons::GALLERY, 12.0).color(p.faint))
        };
        let framed_thumb = if is_sel {
            thumb_inner.border(2.0, p.coral)
        } else {
            t.outlined(thumb_inner)
        };
        recent_grid = recent_grid.child(
            el().key(format!("sb-recent-{}", res.id))
                .role("button")
                .label(res.title.clone())
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut StudioApp| {
                    s.select_result(&rid);
                    s.page = Page::Studio;
                })
                .child(framed_thumb),
        );
    }

    let recent_section = col()
        .w_full()
        .pt(12.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .px(12.0)
                .child(ui::section_label("Recent", t)),
        )
        .child(recent_grid);

    // Server status footer card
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

    let mut title_row = row().w_full().center_y().gap(6.0).child(
        text(server_title)
            .font(Type::LABEL)
            .color(p.ink)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if s.demo_mode {
        title_row = title_row.child(
            t.outlined(
                row()
                    .px(4.0)
                    .py(1.0)
                    .radius(3.0)
                    .fill(p.panel)
                    .child(text("DEMO").font(Type::PX).color(p.brass)),
            ),
        );
    }

    let mut server_card_inner = col()
        .key("sidebar-server-card")
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .radius(6.0)
        .fill(p.card)
        .child(
            row()
                .role("button")
                .label("Server status")
                .w_full()
                .gap(8.0)
                .radius(4.0)
                .hover(p.line)
                .cursor(Cursor::Pointer)
                .center_y()
                .on_press(|s: &mut StudioApp| {
                    s.page = Page::Server;
                    s.sidebar.set_open(false);
                })
                .child(el().size(7.0, 7.0).fill(conn_dot_color))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(title_row)
                        .child(text(status_line).font(Type::SMALL).color(p.muted)),
                ),
        );

    if can_start_service {
        server_card_inner = server_card_inner.child(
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

    let server_footer = col()
        .w_full()
        .px(10.0)
        .pb(10.0)
        .pt(6.0)
        .child(t.framed(server_card_inner));

    let sea = sea_strip(SIDEBAR_WIDTH, t);

    let scroll_body = el()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().pb(8.0).child(wf_list).child(recent_section));

    col()
        .key("sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(p.bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(wf_header)
        .child(scroll_body)
        .child(server_footer)
        .child(sea)
}

/// The sidebar as a leading slide-over under the top bar. The scrim is transparent and closes
/// the drawer on a press outside it.
pub fn build_sidebar_overlay(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    if !s.sidebar.is_open() {
        return None;
    }
    let panel = build_sidebar(s, t)
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .box_shadow(t.hard_shadow());
    Some(
        el().key("sidebar-drawer")
            .pin(
                Some(0.0),
                Some(TITLEBAR_HEIGHT),
                Some(0.0),
                Some(0.0),
            )
            // The scrim starts past the panel, so blank space inside the drawer keeps it open.
            .child(
                el().pin(Some(SIDEBAR_WIDTH), Some(0.0), Some(0.0), Some(0.0))
                    .child(scrim("sidebar-scrim", |s: &mut StudioApp| {
                        s.sidebar.set_open(false)
                    })),
            )
            .child(panel),
    )
}

fn sea_strip(width: f32, t: &StudioTheme) -> El {
    let dark = t.dark;
    let water = t.p.water;
    let water_deep = t.p.water_deep;
    let crest = t.p.crest;
    memo("sidebar-sea", (width.to_bits(), dark), move || {
        let cols = (width / SEA_CELL).ceil() as usize;
        let rows = (SEA_HEIGHT / SEA_CELL).ceil() as usize;
        let mut shape = Shape::new();
        for r in 0..rows {
            let y0 = r as f32 * SEA_CELL;
            let y1 = (y0 + SEA_CELL).min(SEA_HEIGHT);
            let color = if r < 3 { water } else { water_deep };
            shape = shape.fill(
                vec![[0.0, y0], [width, y0], [width, y1], [0.0, y1]],
                color,
            );
        }
        // Crest dashes along row 0 using Shina's deterministic LCG
        let mut seed: u32 = 0xc2e5;
        let mut next = |bound: u32| -> u32 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) % bound
        };
        let mut x = next(5) as usize;
        while x < cols {
            let run = 1 + next(2) as usize;
            let x0 = x as f32 * SEA_CELL;
            let x1 = ((x + run) as f32 * SEA_CELL).min(width);
            shape = shape.fill(
                vec![[x0, 0.0], [x1, 0.0], [x1, SEA_CELL], [x0, SEA_CELL]],
                crest,
            );
            x += run + 3 + next(5) as usize;
        }
        el().key("sidebar-sea")
            .w(width)
            .h(SEA_HEIGHT)
            .shape(shape)
            .a11y_hidden()
    })
}

fn build_activity_capsule(
    s: &StudioApp,
    t: &StudioTheme,
    compact: bool,
    layer: &mut Vec<El>,
) -> El {
    let p = &t.p;
    let k = &t.kit;
    let offline = !s.demo_mode && s.connection == ConnectionState::Disconnected;
    let starting = s.is_starting();
    let can_start = offline
        && !starting
        && !s.profile_ssh_edit.text.trim().is_empty()
        && !s.profile_service_edit.text.trim().is_empty();

    let (status_label, compact_label, dot_color, pct) = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => {
            let frac = (*step as f32 / (*max_steps).max(1) as f32).clamp(0.0, 1.0);
            (
                format!("STEP {step}/{max_steps}"),
                format!("{step}/{max_steps}"),
                p.coral,
                Some(frac),
            )
        }
        _ if starting => (
            "STARTING".to_string(),
            "STARTING".to_string(),
            p.brass,
            None,
        ),
        _ if offline => (
            "OFFLINE".to_string(),
            "OFFLINE".to_string(),
            p.danger,
            None,
        ),
        ActiveRunPhase::Done { duration_secs } => (
            format!("READY · {duration_secs:.1}S"),
            format!("READY · {duration_secs:.1}S"),
            p.sea,
            None,
        ),
        ActiveRunPhase::Failed { .. } => (
            "FAILED".to_string(),
            "FAILED".to_string(),
            p.danger,
            None,
        ),
        ActiveRunPhase::Stopped => (
            "STOPPED".to_string(),
            "STOPPED".to_string(),
            p.brass,
            None,
        ),
        ActiveRunPhase::Idle => ("READY".to_string(), "READY".to_string(), p.sea, None),
    };

    let is_live = pct.is_some();
    let danger = offline || matches!(&s.run_phase, ActiveRunPhase::Failed { .. });
    let (label_color, fill, border) = if is_live {
        (p.coral, Some(p.coral_bg), Some(p.coral))
    } else if danger {
        (p.danger, Some(p.danger_bg), Some(p.danger))
    } else {
        (p.faint, None, None)
    };

    let mut trigger_inner = row()
        .key("activity-capsule")
        .role("button")
        .label("Execution activity and queue")
        .h(28.0)
        .px(match (fill.is_some(), compact) {
            (true, true) => 8.0,
            (true, false) => 10.0,
            (false, _) => 6.0,
        })
        .gap(match (fill.is_some(), compact) {
            (true, true) => 6.0,
            (true, false) => 8.0,
            (false, _) => 6.0,
        })
        .center_y()
        .radius(4.0)
        .fill(fill.unwrap_or(Color::TRANSPARENT))
        .hover(p.line)
        .cursor(Cursor::Pointer)
        .on_press(|s: &mut StudioApp| s.queue_popover_open = !s.queue_popover_open)
        .child(el().size(6.0, 6.0).fill(dot_color))
        .child(
            text(if compact {
                compact_label
            } else {
                status_label
            })
                .font(Type::PX_LABEL)
                .color(label_color),
        );

    if !s.queue.is_empty() {
        trigger_inner = trigger_inner.child(
            t.outlined(
                row()
                    .px(5.0)
                    .py(1.0)
                    .radius(3.0)
                    .fill(p.panel)
                    .child(text(format!("{}", s.queue.len())).font(Type::PX).color(p.brass)),
            ),
        );
    }

    let mut trigger = match border {
        Some(color) => trigger_inner.border(1.0, color),
        None => trigger_inner,
    };
    // At compact widths Start would cover the tabs. The sidebar card and Server page have it.
    if can_start && !compact {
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
    if let Some(frac) = pct {
        pop_body = pop_body.child(pixel_progress_blocks(frac, 24, 9.0, 10.0, t));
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
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .radius(4.0)
                .fill(if running { p.coral_bg } else { p.panel })
                .center_y()
                .child(
                    text(if running {
                        "LIVE".to_string()
                    } else {
                        format!("#{idx}")
                    })
                    .font(Type::PX_LABEL)
                    .color(if running { p.coral } else { p.brass }),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(summary).font(Type::SMALL).color(p.ink))
                        .child(
                            text(job.workflow_name.clone())
                                .font(Type::SMALL)
                                .color(p.faint),
                        ),
                );
            if !running {
                job_row = job_row.child(
                    row()
                        .role("button")
                        .label(format!("Cancel {pid}"))
                        .size(18.0, 18.0)
                        .radius(3.0)
                        .center()
                        .hover(p.line)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| s.cancel_queue_job(&pid))
                        .child(icon(&crate::pixel_icons::CLOSE, 10.0).color(p.muted)),
                );
            }
            pop_body = pop_body.child(
                t.outlined(job_row),
            );
        }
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

fn pixel_progress_blocks(frac: f32, blocks: usize, w: f32, h: f32, t: &StudioTheme) -> El {
    let p = &t.p;
    let filled = ((frac * blocks as f32).round() as usize).min(blocks);
    let mut r = row().center_y().gap(2.0);
    for i in 0..blocks {
        r = r.child(
            el().size(w, h)
                .radius(1.0)
                .fill(if i < filled { p.coral } else { p.line }),
        );
    }
    r
}
