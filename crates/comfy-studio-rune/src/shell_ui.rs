use crate::icons;
use crate::state::{ActiveRunPhase, Page, StudioApp, WorkspaceMode};
use crate::theme::StudioTheme;
use comfy_core::types::ConnectionState;
use comfy_core::workflows::has_unsaved_edits;
use rune::{El, col, el, row, spacer, text};
use rune_kit::shell::{
    self, Sidebar, SidebarRow, SidebarSection, TabItem, TabItemStatus, TabOrientation, TabStrip,
    Toolbar,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant,
    Popover, Placement, SegmentedControl,
};

pub fn build_sidebar(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let active_jobs = s.queue.len()
        + usize::from(matches!(s.run_phase, ActiveRunPhase::Running { .. }) && s.queue.is_empty());

    let nav_items = [
        (Page::Studio, "Studio", &icons::SPARK, "⌘1", if active_jobs > 0 { Some(active_jobs.to_string()) } else { None }),
        (Page::Gallery, "Gallery", &icons::GALLERY, "⌘2", Some(s.results.len().to_string())),
        (Page::Workflows, "Workflows", &icons::WORKFLOWS, "⌘3", Some(s.workflows.len().to_string())),
        (Page::Manager, "Manager & Models", &icons::PACKAGE, "⌘4", Some("1 update".to_string())),
        (Page::Server, "Server", &icons::SERVER, "⌘5", None),
    ];

    let mut sb = Sidebar::new()
        .label("Main navigation")
        .inset(0.0)
        .header_gap(3.0)
        .header_padding(4.0, 12.0)
        .row_gap(3.0);

    for (page, label, glyph, shortcut, count) in nav_items {
        let mut r = SidebarRow::new(label)
            .icon(glyph)
            .height(32.0)
            .selected(s.page == page)
            .on_select(move |s: &mut StudioApp, _| s.page = page);
        if let Some(c) = count {
            r = r.detail(c);
        } else {
            r = r.detail(shortcut);
        }
        sb = sb.header(r.build(k).key(format!("nav-{label}")));
    }

    let wf_rows: Vec<El> = s
        .workflows
        .iter()
        .map(|wf| {
            let id = wf.id.clone();
            let dirty = has_unsaved_edits(wf);
            let mut r = SidebarRow::new(wf.name.clone())
                .icon(&icons::WORKFLOWS)
                .height(31.0)
                .selected(s.active_workflow_id == wf.id && s.page == Page::Studio)
                .detail(wf.source.label())
                .on_select(move |s: &mut StudioApp, _| {
                    s.select_workflow(&id);
                    s.page = Page::Studio;
                });
            if dirty {
                r = r.status(shell::RowStatus::Unread);
            }
            r.build(k).key(format!("sb-wf-{}", wf.id))
        })
        .collect();

    sb = sb.section(
        SidebarSection::new(if s.demo_mode {
            "Demo workflows"
        } else {
            "Server workflows"
        })
        .count(s.workflows.len())
        .rows(wf_rows),
    );

    let conn_dot_color = if s.demo_mode {
        t.warn
    } else {
        match s.connection {
            ConnectionState::Connected => t.ok,
            ConnectionState::Connecting => t.live,
            ConnectionState::Denied | ConnectionState::Disconnected => t.fault,
        }
    };
    let server_title = if s.demo_mode {
        "Demo workspace".to_string()
    } else {
        s.profile.name.clone()
    };
    let vram_line = if let Some(dev) = s.stats.as_ref().and_then(|st| st.devices.first()) {
        let used_gb = dev.vram_total.saturating_sub(dev.vram_free) as f64 / (1u64 << 30) as f64;
        let tot_gb = dev.vram_total as f64 / (1u64 << 30) as f64;
        format!("{used_gb:.1} / {tot_gb:.0} GB VRAM")
    } else {
        "Offline".into()
    };

    let footer = col()
        .w_full()
        .gap(6.0)
        .pt(6.0)
        .child(
            row()
                .key("sidebar-server-card")
                .role("button")
                .label("Server status")
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .radius(k.radius.md)
                .fill(k.c.layer_01)
                .border(0.5, k.c.border_weak)
                .hover(k.c.hover)
                .center_y()
                .on_press(|s: &mut StudioApp| s.page = Page::Server)
                .child(el().size(8.0, 8.0).radius(4.0).fill(conn_dot_color))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(server_title).font(k.ty.ui_medium).color(k.c.text_base))
                        .child(text(vram_line).font(k.ty.small).color(k.c.text_muted)),
                )
                .child(
                    IconButton::new(&icons::SETTINGS)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .label("Settings")
                        .on_press(|s: &mut StudioApp| s.settings_open = true)
                        .build(k)
                        .key("sidebar-settings-btn"),
                ),
        );

    sb.footer(footer).build(k)
}

pub fn build_toolbar(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> Toolbar {
    let k = &t.kit;

    let leading = if s.page == Page::Studio {
        let mode_idx = match s.workspace_mode {
            WorkspaceMode::App => 0,
            WorkspaceMode::Graph => 1,
        };
        row()
            .center_y()
            .gap(8.0)
            .child(
                SegmentedControl::new(&["App Mode", "Node Graph"], Some(mode_idx))
                    .label("Workspace mode")
                    .width(Some(212.0))
                    .on_pick(|s: &mut StudioApp, idx, _| {
                        s.workspace_mode = if idx == 0 {
                            WorkspaceMode::App
                        } else {
                            WorkspaceMode::Graph
                        };
                    })
                    .build(k)
                    .key("workspace-mode-switch"),
            )
    } else {
        let title = match s.page {
            Page::Studio => "Studio",
            Page::Gallery => "Gallery",
            Page::Workflows => "Workflows & Templates",
            Page::Manager => "Manager, Models & Snapshots",
            Page::Server => "Server & Launch Control",
        };
        row()
            .center_y()
            .child(text(title).font(k.ty.body_medium).color(k.c.text_base))
    };

    let center = build_activity_capsule(s, t, layer);

    let trailing = row()
        .center_y()
        .gap(4.0)
        .child(
            IconButton::new(&icons::SEARCH)
                .variant(IconButtonVariant::GhostMuted)
                .label("Command palette")
                .shortcut("⌘K")
                .on_press(|s: &mut StudioApp| s.palette_open = true)
                .build(k)
                .key("toolbar-palette"),
        )
        .child(
            IconButton::new(&icons::SAVE)
                .variant(IconButtonVariant::GhostMuted)
                .label("Save workflow or recipe")
                .shortcut("⌘S")
                .on_press(|s: &mut StudioApp| s.save_dialog_open = true)
                .build(k)
                .key("toolbar-save"),
        )
        .child(
            IconButton::new(if t.dark { &icons::SUN } else { &icons::MOON })
                .variant(IconButtonVariant::GhostMuted)
                .label("Toggle appearance")
                .on_press(|s: &mut StudioApp| {
                    s.appearance = match s.appearance {
                        crate::theme::AppearanceMode::Dark => crate::theme::AppearanceMode::Light,
                        _ => crate::theme::AppearanceMode::Dark,
                    };
                })
                .build(k)
                .key("toolbar-theme"),
        )
        .child(
            IconButton::new(&shell::INSPECTOR)
                .variant(IconButtonVariant::GhostMuted)
                .expanded(s.inspector.is_open())
                .label(if s.inspector.is_open() {
                    "Hide inspector"
                } else {
                    "Show inspector"
                })
                .on_press(|s: &mut StudioApp| s.inspector.toggle())
                .build(k)
                .key("toolbar-inspector"),
        );

    Toolbar::new()
        .leading(leading)
        .center(center)
        .trailing(trailing)
}

pub fn build_workflow_tab_bar(
    s: &StudioApp,
    t: &StudioTheme,
    viewport_w: Option<f32>,
    layer: &mut Vec<El>,
) -> El {
    let k = &t.kit;
    let running_wf = s.queue.first().map(|j| j.workflow_name.as_str());

    let items: Vec<TabItem<'_, StudioApp>> = s
        .open_tabs
        .iter()
        .filter_map(|tab_id| s.workflows.iter().find(|w| &w.id == tab_id))
        .map(|wf| {
            let is_busy = running_wf == Some(wf.name.as_str())
                && matches!(s.run_phase, ActiveRunPhase::Running { .. });
            let status = if is_busy {
                Some(TabItemStatus::Busy)
            } else if has_unsaved_edits(wf) {
                Some(TabItemStatus::Unread)
            } else {
                None
            };
            TabItem::new(wf.id.as_str(), wf.name.as_str())
                .icon(if wf.opens_in_app_mode {
                    &icons::SPARK
                } else {
                    &icons::GRAPH
                })
                .status(status)
                .closable(s.open_tabs.len() > 1)
        })
        .collect();

    let new_tab = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Regular)
        .label("New workflow tab")
        .on_press(|s: &mut StudioApp| s.new_workflow_tab())
        .build(k)
        .key("new-workflow-tab");

    let strip = TabStrip::new("workflow-tabs", TabOrientation::Horizontal)
        .label("Open workflows")
        .tabs(items)
        .active(Some(s.active_workflow_id.as_str()))
        .viewport_width(viewport_w.map(|w| (w - 24.0).max(160.0)))
        .drag_state(&s.tab_drag, |s: &mut StudioApp| &mut s.tab_drag)
        .fill(k.c.layer_01)
        .trailing_action(new_tab)
        .on_select(|s: &mut StudioApp, id, _| s.select_workflow(id))
        .on_close(|s: &mut StudioApp, id, _| s.close_tab(id))
        .on_reorder(|s: &mut StudioApp, mv, _| {
            if mv.from < s.open_tabs.len() && mv.to < s.open_tabs.len() {
                let item = s.open_tabs.remove(mv.from);
                s.open_tabs.insert(mv.to, item);
            }
        })
        .build_layered(k, layer);

    row()
        .key("workflow-tabs-bar")
        .w_full()
        .h(36.0)
        .px(12.0)
        .center_y()
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
        .child(strip)
}

fn build_activity_capsule(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let (status_label, detail, dot_color, pct) = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => {
            let p = (*step as f32 / (*max_steps).max(1) as f32).clamp(0.0, 1.0);
            (
                if s.live_preview { "Developing" } else { "Generating" },
                format!("Step {step}/{max_steps}"),
                t.live,
                Some(p),
            )
        }
        ActiveRunPhase::Done { duration_secs } => (
            "Run complete",
            format!("{duration_secs:.1}s"),
            t.ok,
            None,
        ),
        ActiveRunPhase::Failed { message } => ("Run failed", message.chars().take(24).collect(), t.fault, None),
        ActiveRunPhase::Stopped => ("Stopped", String::new(), t.warn, None),
        ActiveRunPhase::Idle => (
            if s.demo_mode { "Ready · Demo" } else { "Ready" },
            String::new(),
            k.c.text_faint,
            None,
        ),
    };

    let is_live = pct.is_some();
    let mut trigger = row()
        .key("activity-capsule")
        .role("button")
        .label("Execution activity and queue")
        .h(28.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(14.0)
        .fill(if is_live { t.live_wash } else { k.c.layer_01 })
        .border(0.5, if is_live { t.live.alpha(0.45) } else { k.c.border_base })
        .hover(k.c.hover)
        .on_press(|s: &mut StudioApp| s.queue_popover_open = !s.queue_popover_open)
        .child(el().size(7.0, 7.0).radius(3.5).fill(dot_color))
        .child(
            text(status_label)
                .font(k.ty.small_medium)
                .color(if is_live { t.live } else { k.c.text_base }),
        );

    if !detail.is_empty() {
        trigger = trigger.child(text(detail.clone()).font(k.ty.small).color(k.c.text_muted));
    }
    if !s.queue.is_empty() {
        trigger = trigger.child(
            Badge::new(format!("{}", s.queue.len()))
                .variant(BadgeVariant::Subtle)
                .build(k),
        );
    }

    let mut pop_body = col().w(300.0).gap(8.0);
    if let Some(p) = pct {
        pop_body = pop_body.child(
            el().w_full()
                .h(4.0)
                .radius(2.0)
                .fill(k.c.layer_03)
                .child(el().w(300.0 * p).h(4.0).radius(2.0).fill(t.live)),
        );
    }
    if s.queue.is_empty() {
        pop_body = pop_body.child(
            text("No pending runs in the ComfyUI queue.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    } else {
        for (idx, job) in s.queue.iter().enumerate() {
            let summary = if job.summary.is_empty() {
                job.workflow_name.clone()
            } else {
                job.summary.chars().take(48).collect()
            };
            pop_body = pop_body.child(
                row()
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .gap(8.0)
                    .radius(k.radius.sm)
                    .fill(if job.running { t.live_wash } else { k.c.layer_02 })
                    .center_y()
                    .child(
                        text(if job.running {
                            "LIVE".to_string()
                        } else {
                            format!("#{idx}")
                        })
                        .font(k.ty.small_medium)
                        .color(if job.running { t.live } else { k.c.text_muted }),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(summary).font(k.ty.small).color(k.c.text_base))
                            .child(
                                text(job.workflow_name.clone())
                                    .font(k.ty.small)
                                    .color(k.c.text_faint),
                            ),
                    ),
            );
        }
        pop_body = pop_body.child(
            row().w_full().child(spacer()).child(
                Button::new("Stop & clear queue")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut StudioApp| {
                        s.stop_runs();
                        s.queue_popover_open = false;
                    })
                    .build(k),
            ),
        );
    }

    Popover::new("queue-popover")
        .trigger(trigger)
        .title("Execution Queue & Job History")
        .placement(Placement::Bottom)
        .open(s.queue_popover_open)
        .on_close(|s: &mut StudioApp| s.queue_popover_open = false)
        .child(pop_body)
        .build(k, layer)
}
