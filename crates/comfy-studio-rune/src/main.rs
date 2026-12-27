// Hide the console window on Windows release builds while keeping `--snap` / `--tree` CLI output in debug builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
#[allow(dead_code)]
mod brand;
mod compare;
mod create_view;
mod composer;
mod controls;
mod dialogs;
mod dither;
mod graph_view;
mod icons;
mod imports;
mod library_views;
mod manager_views;
mod media;
mod menus;
mod illustration;
mod sheet_view;
mod panel;
#[cfg(test)]
mod perf_tests;
mod platform;
mod preset_art;
mod projects;
mod qa_fixtures;
mod run_summary_ui;
mod settings;
mod shell_ui;
mod shortcuts;
mod source;
mod stage;
mod state;
mod studio_view;
mod take_index;
mod theme;
mod ui;
mod updates;
mod viewer;
mod workflow_chooser;
mod workflows_page;

use dialogs::mount_dialogs;
use graph_view::build_node_graph_mode;
use library_views::{build_gallery_page, build_workflows_page};
use manager_views::{build_manager_page, build_server_page};
use rune::{App, AppSpec, Chrome, Cx, El, Key, KeyEvent, Tx, col, row, text};
use rune_kit::shell;
use shell_ui::{build_mac_sidebar, build_rail, build_sidebar_overlay, build_topbar};
use state::{ActiveRunPhase, ManagerSection, Page, StudioApp, WorkspaceMode};
use studio_view::build_studio_app_mode;
use theme::{AppearanceMode, StudioTheme, Type};
use ui::{ToastAction, ToastItem, ToastTone};

fn view(s: &StudioApp, cx: &mut Cx<StudioApp>) -> El {
    s.reduced_motion.set(cx.is_reduced_motion());
    let dark = if s.scene_theme_override {
        cx.system_dark()
    } else {
        s.appearance.resolve(cx.system_dark())
    };
    let t = StudioTheme::build(dark);
    cx.caption_color(t.p.ink);
    let p = &t.p;
    let mut layer: Vec<El> = Vec::new();
    if s.icon_sheet {
        return icons::sheet(&t, s);
    }

    let main_body = match s.page {
        Page::Studio => {
            let mut pane = col().grow(1.0).min_w(0.0).h_full().min_h(0.0);
            let inner = match s.workspace_mode {
                WorkspaceMode::App => {
                    if !s.viewer_fullscreen {
                        pane = with_prompt_notice(s, &t, pane);
                    }
                    build_studio_app_mode(s, &t, cx.is_reduced_motion(), &mut layer)
                }
                WorkspaceMode::Graph => build_node_graph_mode(s, &t),
            };
            row()
                .key("main-pane")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(pane.child(inner))
        }
        Page::Gallery => build_gallery_page(s, &t, cx.is_reduced_motion()),
        Page::Workflows => build_workflows_page(s, &t),
        Page::Manager => build_manager_page(s, &t),
        Page::Server => build_server_page(s, &t),
    };

    let main_with_banner = if let Some(msg) = &s.status_banner {
        col()
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .fill(p.canvas)
            .child(
                row()
                    .key("status-banner")
                    .w_full()
                    .px(16.0)
                    .py(8.0)
                    .fill(p.well)
                    .center_y()
                    .child(rune::el().size(6.0, 6.0).radius(3.0).fill(p.warn).mr(10.0))
                    .child(
                        text(msg.clone())
                            .font(Type::SMALL)
                            .color(p.muted)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap(),
                    )
                    .child(ui::icon_button(
                        &icons::CLOSE,
                        "Dismiss",
                        false,
                        false,
                        &t,
                        |s: &mut StudioApp| s.status_banner = None,
                    )),
            )
            // The page takes what the banner leaves, so nothing runs off the bottom.
            .child(col().w_full().grow(1.0).min_h(0.0).child(main_body))
    } else {
        col()
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .fill(p.canvas)
            .child(main_body)
    };

    let topbar = build_topbar(s, &t, cx.chrome_insets(), cx.is_full_screen(), &mut layer);
    let base = if platform::mac() {
        // A Mac window: the sidebar runs the full height with the traffic lights in its top
        // band, and the toolbar and page sit beside it. In a see-through window the root
        // stays clear so the sidebar's glass shows the desktop; the content column fills.
        let content = col()
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .fill(p.canvas)
            .child(topbar)
            .child(col().w_full().grow(1.0).min_h(0.0).child(main_with_banner));
        let mut base = row().w_full().h_full();
        if !platform::translucent() {
            base = base.fill(p.canvas);
        }
        if !s.mac_sidebar_hidden && !s.inspecting_create() {
            base = base.child(build_mac_sidebar(s, &t));
        }
        base.child(content)
    } else {
        let mut workspace = row().w_full().grow(1.0).min_h(0.0);
        if !s.inspecting_create() {
            workspace = workspace.child(build_rail(s, &t));
        }
        let workspace = workspace.child(main_with_banner);
        col()
            .w_full()
            .h_full()
            .fill(p.canvas)
            .child(topbar)
            .child(workspace)
    };

    // After the page's own overlays, so the switcher is never behind the Tune drawer.
    if let Some(switcher) = build_sidebar_overlay(s, &t) {
        layer.push(switcher);
    }
    if let Some(id) = s.tile_menu.as_ref()
        && let Some(r) = s.results.iter().find(|r| &r.id == id)
    {
        layer.push(rune_kit::scrim("tile-more-scrim", |s: &mut StudioApp| {
            s.tile_menu = None
        }));
        let mut menu = col().w(210.).padding(8.).gap(2.).radius(12.);
        for (name, enabled) in stage::tile_menu_entries(s, r) {
            let id = id.clone();
            menu = menu.child(ui::button(
                name,
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Md,
                !enabled,
                &t,
                move |s: &mut StudioApp| stage::run_tile_menu(s, &id, name),
            ))
        }
        layer.push(
            t.floating(menu)
                .anchored("tile-more", rune::Side::Bottom, rune::Align::End, 6.),
        )
    }
    viewer::mount_fullscreen_viewer(
        s,
        &t,
        cx.is_reduced_motion(),
        cx.chrome_insets(),
        cx.is_full_screen(),
        &mut layer,
    );
    if !s.viewer_fullscreen && !s.inspecting_create()
        && matches!(s.page, Page::Gallery | Page::Studio)
        && let Some(tray) = compare::tray(s, &t)
    {
        layer.push(tray)
    }
    if let Some(view) = compare::view(s, &t, cx.chrome_insets()) {
        layer.push(view)
    }
    mount_dialogs(s, &t, &mut layer);

    // A ready update waits top right, under the title strip, clear of the composer.
    if !s.inspect && let Some(prompt) = dialogs::update_prompt(s, &t) {
        layer.push(
            rune::el()
                .pin(None, Some(theme::titlebar_height() + 8.0), Some(16.0), None)
                .child(prompt),
        );
    }
    let mut floating = s.toasts.iter()
        .filter(|n| !s.can_open_tune_drawer() || !is_prompt_notice(n))
        .peekable();
    if floating.peek().is_some() {
        let items: Vec<ToastItem> = floating
            .map(|n| ToastItem {
                id: n.id,
                tone: match n.tone {
                    state::NoticeTone::Info => ToastTone::Info,
                    state::NoticeTone::Success => ToastTone::Success,
                    state::NoticeTone::Error => ToastTone::Error,
                },
                message: n.message.clone(),
                action: n.action.as_ref().map(|(label, act)| {
                    (
                        label.clone(),
                        match act {
                            state::NoticeAction::RetryConnect => ToastAction::RetryConnect,
                            state::NoticeAction::OpenServer => ToastAction::OpenServer,
                            state::NoticeAction::ViewLogs => ToastAction::ViewLogs,
                            state::NoticeAction::OpenGallery => ToastAction::OpenGallery,
                            state::NoticeAction::UseWorkflowPrompt => ToastAction::UseWorkflowPrompt,
                            state::NoticeAction::OpenWorkflows => ToastAction::OpenWorkflows,
                        },
                    )
                }),
            })
            .collect();
        layer.push(
            rune::el()
                .pin(None, None, Some(16.0), Some(16.0))
                .child(ui::toast_stack(
                    &items,
                    &t,
                    |s: &mut StudioApp, id| s.dismiss_toast(id),
                    |s: &mut StudioApp, act| {
                        let mapped = match act {
                            ToastAction::RetryConnect => state::NoticeAction::RetryConnect,
                            ToastAction::OpenServer => state::NoticeAction::OpenServer,
                            ToastAction::ViewLogs => state::NoticeAction::ViewLogs,
                            ToastAction::OpenGallery => state::NoticeAction::OpenGallery,
                            ToastAction::UseWorkflowPrompt => state::NoticeAction::UseWorkflowPrompt,
                            ToastAction::OpenWorkflows => state::NoticeAction::OpenWorkflows,
                        };
                        s.run_toast_action(mapped);
                    },
                )),
        );
    }

    // A paste with no field focused: images and image files land in the Studio feed.
    rune_kit::root(base, layer).on_paste_content(|s: &mut StudioApp, content, _| {
        if s.page == Page::Studio {
            s.paste_images(content);
        }
    })
}

fn is_prompt_notice(n: &state::NoticeToast) -> bool {
    matches!(n.action, Some((_, state::NoticeAction::UseWorkflowPrompt)))
}

/// Reserve a keyed row above the editor without remounting it when the notice expires.
fn with_prompt_notice(s: &StudioApp, t: &StudioTheme, pane: El) -> El {
    let Some(n) = s.toasts.iter().find(|n| is_prompt_notice(n)) else {
        return pane;
    };
    let Some((label, _)) = &n.action else { return pane };
    let id = n.id;
    let notice = row()
        .key(format!("toast-{id}"))
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .center()
        .fill(t.p.accent_bg)
        .child(text(n.message.clone()).font(Type::LABEL).color(t.p.ink))
        .child(ui::button(
            label, ui::ButtonVariant::Secondary, ui::ButtonSize::Sm, false, t,
            move |s: &mut StudioApp| {
                s.run_toast_action(state::NoticeAction::UseWorkflowPrompt);
                s.dismiss_toast(id);
            },
        ).key("restore-workflow-prompt"))
        .child(ui::icon_button(&icons::CLOSE, "Dismiss", false, false, t,
            move |s: &mut StudioApp| s.dismiss_toast(id)));
    pane.child(notice)
}

fn on_key(s: &mut StudioApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let modal_open = s.modal_open();
    if ev.key == Key::Escape {
        if tx.key_repeat() {
            return true;
        }
        if s.dismiss_top_overlay() {
            tx.animated();
            return true;
        }
        if s.source.is_some() {
            s.detach_source();
            return true;
        }
    }
    if modal_open {
        return false;
    }
    // Window full screen: F11 on Windows/Linux, Control-Command-F on macOS. It is
    // not the viewer, and Esc never leaves it (dismissal handles the viewer first).
    if (!cfg!(target_os = "macos") && ev.key == Key::Function(11))
        || (cfg!(target_os = "macos")
            && ev.mods.ctrl
            && ev.is_command('f')
            && !ev.mods.shift
            && !ev.mods.alt)
    {
        tx.toggle_full_screen();
        return true;
    }
    // Mod+. toggles the panel in the current host and puts the caret in the
    // prompt when opening. Native Command+. on macOS arrives as
    // `Key::Command`, which `is_command` matches; Ctrl+. works everywhere.
    // It also works while the prompt has focus.
    if !ev.mods.shift
        && !ev.mods.alt
        && !s.transient_open()
        && (ev.is_command('.')
            || (matches!(&ev.key, Key::Text(t) if t == ".")
                && (ev.mods.ctrl || ev.mods.cmd)))
    {
        if s.inspect && s.can_open_tune_drawer() {
            viewer::toggle_focus_panel(s, tx);
        } else if s.viewer_fullscreen {
            if s.can_open_tune_drawer() {
                let opening = !crate::panel::panel_open(s, viewer::Host::Viewer);
                crate::panel::toggle_panel(s, viewer::Host::Viewer);
                if opening {
                    s.focus_composer = true;
                }
            }
        } else if s.page == Page::Studio && s.workspace_mode == WorkspaceMode::App {
            let host = if s.single_view {
                viewer::Host::Single
            } else {
                viewer::Host::Feed
            };
            let opening = !crate::panel::panel_open(s, host);
            crate::panel::toggle_panel(s, host);
            if opening {
                s.focus_composer = true;
            }
        }
        return true;
    }
    let tray_size = s.tray().len();
    if let Some(v) = &mut s.compare_view {
        return v.press(&ev.key, tray_size);
    }
    let typing = s.typing();
    let transient_open = s.transient_open();
    let plain = !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    if s.viewer_fullscreen && !typing && !transient_open {
        if matches!(&ev.key, Key::Text(k) if k == "/") && plain && s.can_open_tune_drawer() {
            viewer::show_prompt_panel(s, tx);
            return true;
        }
        if matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("p")) && plain {
            s.live_preview = !s.live_preview;
            return true;
        }
        if matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("h")) && plain {
            viewer::toggle_inspect(s, tx);
            return true;
        }
        if matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("i")) && plain {
            if s.can_open_tune_drawer() {
                // I opens the docked panel on Details when it is closed.
                if !crate::panel::panel_open(s, viewer::Host::Viewer) {
                    if s.inspect {
                        s.inspect_panel = true;
                    } else {
                        s.panel_viewer = true;
                    }
                    s.panel_details = true;
                } else {
                    s.panel_details = !s.panel_details;
                }
                s.save_settings();
            } else {
                s.viewer_info_open = !s.viewer_info_open;
            }
            return true;
        }
        if matches!(&ev.key, Key::Text(k) if k == " ")
            && plain
            && let Some(id) = viewer::shown(s)
                .res
                .filter(|r| r.animated)
                .map(|r| r.id.clone())
        {
            s.toggle_transport(&[id]);
            return true;
        }
        if (ev.is_command('f') && ev.mods.shift)
            || (plain && matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("f")))
        {
            s.close_viewer();
            tx.animated();
            return true;
        }
    }
    // `/` on the stage always docks the panel on Make with the caret in the
    // prompt, in Single and Feed as in the viewer. It never closes the panel.
    if !s.viewer_fullscreen
        && s.page == Page::Studio
        && s.workspace_mode == WorkspaceMode::App
        && plain
        && !typing
        && !transient_open
        && matches!(&ev.key, Key::Text(k) if k == "/")
        && s.can_open_tune_drawer()
    {
        if s.inspect {
            s.inspect_panel = true;
        } else if s.single_view {
            s.panel_single = true;
        } else {
            s.panel_feed = true;
        }
        s.panel_details = false;
        s.save_settings();
        s.focus_composer = true;
        return true;
    }
    // Mod+Shift+C copies the open or selected take's prompt. Mod+C stays text copy.
    if ev.is_command('c')
        && ev.mods.shift
        && !ev.mods.alt
        && !transient_open
        && !typing
        && matches!(s.page, Page::Studio | Page::Gallery)
        && (s.viewer_fullscreen || s.workspace_mode == WorkspaceMode::App)
        && let Some(id) = if s.viewer_fullscreen {
            viewer::shown(s).res.map(|r| r.id.clone())
        } else {
            s.selected_result_id.clone()
        }
    {
        s.copy_result_prompt(&id);
        return true;
    }
    if !transient_open
        && !typing
        && !ev.mods.cmd
        && !ev.mods.ctrl
        && matches!(s.page, Page::Studio | Page::Gallery)
        && (s.viewer_fullscreen || s.workspace_mode == WorkspaceMode::App)
        && let Key::Text(ch) = &ev.key
        && let Some(id) = if s.viewer_fullscreen {
            let shown = viewer::shown(s);
            (!shown.live)
                .then_some(shown.res)
                .flatten()
                .map(|r| r.id.clone())
        } else {
            s.selected_result_id.clone()
        }
    {
        use comfy_core::types::ActionKind::*;
        let arm = |s: &mut StudioApp, action, allow_run| {
            if s.viewer_fullscreen {
                s.arm_action_in_viewer(action, &id, allow_run);
            } else {
                s.arm_action(action, &id, allow_run);
            }
        };
        match ch.to_ascii_lowercase().as_str() {
            "v" => arm(s, Vary, !ev.mods.alt),
            "e" => arm(s, Edit, false),
            "a" => arm(s, Animate, false),
            "u" => arm(s, Upscale, !ev.mods.alt),
            "r" => s.rerun(&id),
            "s" => s.toggle_favorite(&id),
            "c" if ev.mods.shift => compare::open(s),
            "c" => s.toggle_compare(&id),
            "g" => {
                if s.viewer_fullscreen && s.take(&id).is_some_and(|r| !r.prompt.is_empty()) {
                    s.close_viewer();
                }
                s.open_result_in_graph(&id);
            }
            _ => {}
        }
        if matches!(
            ch.to_ascii_lowercase().as_str(),
            "v" | "e" | "a" | "u" | "r" | "s" | "c" | "g"
        ) {
            return true;
        }
    }
    if matches!(&ev.key, Key::Text(t) if t == "?" && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt)
        && !typing
        && !s.palette_open
        && !s.save_dialog_open
        && !s.settings_open
        && s.rename_tab_id.is_none()
        && s.delete_confirm_id.is_none()
    {
        s.shortcut_sheet_open = !s.shortcut_sheet_open;
        return true;
    }
    if ev.is_command('e') || (ev.is_command('i') && ev.mods.alt) {
        // Ctrl+E opens the panel at All controls in a panel host (brief 3.3); the
        // Tune drawer toggle remains where no panel hosts the controls.
        let panel_host = if s.viewer_fullscreen {
            Some(viewer::Host::Viewer)
        } else if s.page == Page::Studio && s.workspace_mode == WorkspaceMode::App {
            Some(if s.single_view {
                viewer::Host::Single
            } else {
                viewer::Host::Feed
            })
        } else {
            None
        };
        if let Some(host) = panel_host.filter(|_| s.can_open_tune_drawer()) {
            if !crate::panel::panel_open(s, host) {
                crate::panel::toggle_panel(s, host);
            }
            s.panel_controls_open = true;
            s.save_settings();
            tx.scroll_into_view("settings-all-controls");
        } else if s.can_open_tune_drawer()
            && (!s.viewer_fullscreen
                || !crate::panel::panel_open(s, viewer::Host::Viewer))
        {
            s.tune_drawer_open = !s.tune_drawer_open;
            s.inspector.set_open(false);
        }
        return true;
    }
    // Mod+[ and Mod+] step workflows, Mod+Shift+[ and Mod+Shift+] model files. Other
    // typing fields keep their keys; the prompt and Avoid fields handle them themselves.
    if s.page == Page::Studio
        && s.workspace_mode == WorkspaceMode::App
        && !typing
        && !transient_open
        && composer::workflow_step_keys(s, &ev)
    {
        return true;
    }
    // Focus follows a single picture from either Create layout.
    if s.page == Page::Studio
        && s.workspace_mode == WorkspaceMode::App
        && !s.viewer_fullscreen
        && (s.inspect || !s.shown_indices().is_empty() || !s.queue.is_empty()
            || matches!(s.run_phase, ActiveRunPhase::Running { .. }))
        && matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("h"))
        && plain
        && !typing
        && !transient_open
    {
        viewer::toggle_inspect(s, tx);
        return true;
    }
    if ev.is_command('b') && !ev.mods.shift && !ev.mods.alt {
        if !s.viewer_fullscreen {
            s.sidebar.toggle();
        }
        return true;
    }
    // In the single view, P shows or hides the run's step previews, as in the viewer.
    if s.single_view
        && s.page == Page::Studio
        && s.workspace_mode == WorkspaceMode::App
        && !s.viewer_fullscreen
        && matches!(&ev.key, Key::Text(k) if k.eq_ignore_ascii_case("p"))
        && !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
        && !typing
        && !transient_open
    {
        s.live_preview = !s.live_preview;
        return true;
    }
    if (ev.key == Key::Left || ev.key == Key::Right)
        && s.page == Page::Studio
        && s.workspace_mode == WorkspaceMode::App
        && !s.viewer_fullscreen
        && !s.palette_open
        && !s.save_dialog_open
        && !s.settings_open
        && !s.shortcut_sheet_open
        && s.rename_tab_id.is_none()
        && s.delete_confirm_id.is_none()
        && s.open_chip.is_none()
        && !s.queue_popover_open
        && !s.tune_drawer_open
        && !typing
        && !s.controls_filter.focused
        && s.number_target.is_none()
    {
        let delta = if ev.key == Key::Left { -1 } else { 1 };
        viewer::step_fullscreen_result(s, delta);
        // Bring the newly selected tile into view; it may be scrolled off screen.
        if let Some(pid) = s
            .selected_result_id
            .as_ref()
            .and_then(|id| s.take(id))
            .map(|r| r.prompt_id.clone())
        {
            tx.scroll_into_view(format!("filmstrip-{pid}"));
        }
        return true;
    }
    if !s.viewer_fullscreen
        && !typing
        && !transient_open
        && ((ev.is_command('f') && ev.mods.shift)
            || (plain
                && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f"))
                && s.page == Page::Studio
                && s.workspace_mode == WorkspaceMode::App))
    {
        viewer::open_fullscreen_viewer(s, tx);
        return true;
    }
    // On a Mac, ⌃⌘S folds the window's sidebar away, as in Finder and Mail; ⌘⇧B still
    // opens the workflow switcher.
    if platform::mac() && ev.is_command('s') && ev.mods.ctrl && !ev.mods.shift && !ev.mods.alt {
        if !s.viewer_fullscreen {
            s.mac_sidebar_hidden = !s.mac_sidebar_hidden;
        }
        return true;
    }
    if shell::is_sidebar_toggle(ev) || (ev.is_command('s') && ev.mods.alt) {
        if !s.viewer_fullscreen {
            s.sidebar.toggle();
        }
        return true;
    }
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        return true;
    }
    if ev.is_command('s') && !ev.mods.alt && !ev.mods.shift {
        s.save_dialog_open = true;
        return true;
    }
    if ev.is_command(',') {
        s.settings_open = !s.settings_open;
        return true;
    }
    if ev.is_command('t') {
        s.new_workflow_tab();
        return true;
    }
    if ev.is_command('g') && ev.mods.shift {
        s.page = Page::Studio;
        s.single_view = !s.single_view;
        return true;
    }
    if ev.is_command('g') {
        s.page = Page::Studio;
        match s.workspace_mode {
            WorkspaceMode::App => s.enter_graph_mode(),
            WorkspaceMode::Graph => s.leave_graph_mode(),
        }
        return true;
    }
    if composer::run_keys(s, ev) {
        return true;
    }
    if ev.is_command('1') {
        s.page = Page::Studio;
        return true;
    }
    if ev.is_command('2') {
        s.page = Page::Gallery;
        return true;
    }
    if ev.is_command('3') {
        s.page = Page::Workflows;
        return true;
    }
    if ev.is_command('4') {
        s.page = Page::Manager;
        return true;
    }
    if ev.is_command('5') {
        s.page = Page::Server;
        return true;
    }
    false
}

// Deterministic scenes for headless agent inspection (`--scene <name> --snap <out.png>`)
/// Drop every kind of art for one take, so a scene can show the state a take
/// with nothing loaded is actually in (offline, failed, fetching).
fn scene_clear_take_art(s: &mut StudioApp, id: &str) {
    // Enter the demo workspace first: it otherwise enters on the first poll,
    // after the scene setup, and would render every take's art back.
    if s.demo_mode {
        s.enter_demo();
    }
    // Clear the whole group, siblings included: the stage can borrow a
    // sibling's frame, which would announce Ready for this fixture.
    let root = s
        .take(id)
        .and_then(|r| r.parent.clone())
        .unwrap_or_else(|| id.to_string());
    let ids: Vec<String> = s
        .results
        .iter()
        .filter(|r| r.id == root || r.parent.as_deref() == Some(root.as_str()))
        .map(|r| r.id.clone())
        .collect();
    for gid in &ids {
        s.result_images.remove(gid);
        s.demo_art.remove(gid);
        s.demo_frames.remove(gid);
        s.clip_paths.remove(gid);
    }
    // The demo player would regenerate the group's frames on the next poll.
    s.demo_group.clear();
    s.playing_demo = None;
}

fn scene_studio_live(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.queue.push(state::QueuedJob {
        prompt_id: "live-01".into(),
        workflow_name: "Anima Portrait + LoRA".into(),
        summary: "1girl, solo, observatory dome, starlight, brass telescope".into(),
        state: comfy_core::jobs::JobState::Running {
            step: 16,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "live-01".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
}

/// Two style workflows with the two-part prompt ("Style prompt" and "Your prompt"), the
/// person's prompt typed once, on the Make panel.
fn scene_studio_split(s: &mut StudioApp) {
    scene_studio_live(s);
    s.single_view = true;
    s.panel_single = true;
    s.panel_feed = true;
    for (id, name, style) in [
        ("split-mel", "Anima @mel", "@mel, masterpiece, best quality, newest, very aesthetic"),
        ("split-moss", "Moss + Diives", "by moss, by diives, masterpiece, best quality"),
    ] {
        let mut wf = comfy_core::workflows::split_prompt_example(
            id,
            style,
            "1girl, solo, full body, standing, simple background",
        );
        wf.name = name.into();
        s.capture_baseline(&wf);
        s.workflows.push(wf);
    }
    s.pick_workflow("split-mel");
    s.prompt_edit
        .replace_text("rukia kuchiki, black kimono, sitting on a veranda, cherry blossoms, evening light");
    s.sync_prompt_edits_to_workflow();
}

/// The five workflows a real server switches between, with their real long names and
/// heads, pinned in the quick switcher, and JANIMA BunnySlop active with its LoRA on.
fn scene_server_workflows(s: &mut StudioApp) {
    use comfy_core::workflows::{primary_prompt_target, remove_lora};
    let subject = "1girl, solo, observatory dome, starlight, brass telescope, cel shading, crisp lineart";
    let anima_head = "masterpiece, best quality, amazing quality, very aesthetic, absurdres, newest";
    let specs: [(&str, &str, &str, Option<&str>, &str); 5] = [
        (
            "srv-janima-bunny",
            "JANIMA Anima - BunnySlop HiRes",
            "starter-anima",
            Some("BunnySlop_anima_v1.safetensors"),
            "@sl0p, masterpiece, highres, absurdres, newest, best quality, score_7",
        ),
        ("srv-janima-clean", "JANIMA Anima - Clean HiRes", "starter-anima", None, anima_head),
        ("srv-anima-aesthetic", "Anima Aesthetic v1.1 - Beach", "starter-anima", None, anima_head),
        ("srv-one-obsession", "One Obsession Anima v5 Turbo - Beach", "starter-anima", None, anima_head),
        (
            "srv-krea2-ollie",
            "Krea2 Sick Ollie - Manga Sketch",
            // The demo server has no Krea 2 model, so the scene runs it on the Anima graph.
            "starter-anima",
            None,
            "manga_sketch, full color illustration, vibrant colors",
        ),
    ];
    let defs = s.definitions.clone();
    for (id, name, from, lora, head) in specs {
        let Some(mut w) = s.workflows.iter().find(|w| w.id == from).cloned() else {
            continue;
        };
        w.id = id.into();
        w.name = name.into();
        w.source = comfy_core::types::WorkflowSource::Server;
        w.server_file = Some(format!("workflows/{name}.json"));
        w.pinned.clear();
        match lora {
            Some(file) => {
                if let Some(n) = w.prompt.get_mut("8") {
                    n.inputs.insert("lora_name".into(), serde_json::json!(file));
                    n.inputs.insert("strength_model".into(), serde_json::json!(0.8));
                }
            }
            None if w.prompt.contains_key("8") => {
                if let Ok(next) = remove_lora(&w.prompt, "8", &defs) {
                    w.prompt = next;
                }
            }
            None => {}
        }
        if let Some((nid, key, _)) = primary_prompt_target(&w.prompt)
            && let Some(n) = w.prompt.get_mut(&nid)
        {
            n.inputs.insert(key, serde_json::json!(format!("{head}, {subject}")));
        }
        s.workflows.push(w);
    }
    s.graph_revision += 1;
    s.quick_pins = specs.iter().map(|(id, ..)| id.to_string()).collect();
    s.select_workflow("srv-janima-bunny");
}

/// The comparison loop: one character prompt run on JANIMA BunnySlop and Anima
/// Aesthetic, then a switch to Krea2 and a run on it still going, side by side.
fn scene_create_compare(s: &mut StudioApp) {
    // Enter the demo first: it would otherwise reset the takes on the first poll.
    if s.demo_mode {
        s.enter_demo();
    }
    scene_server_workflows(s);
    // The compare scenes show the side by side stage, which is an explicit choice now.
    s.single_view = false;
    let subject = "1girl, solo, observatory dome, starlight, brass telescope, cel shading, crisp lineart";
    let base = s.results.iter().find(|r| r.prompt_id == "run-02").map(|r| (**r).clone());
    let Some(base) = base else { return };
    let takes = [
        ("cmp-01", "JANIMA Anima - BunnySlop HiRes", "@sl0p, masterpiece, highres, best quality", 896, 1152),
        ("cmp-02", "Anima Aesthetic v1.1 - Beach", "masterpiece, best quality, very aesthetic", 832, 1216),
    ];
    for (n, (pid, workflow, head, w, h)) in takes.into_iter().enumerate() {
        let mut r = base.clone();
        r.id = format!("demo|{pid}|9|/{pid}.png");
        r.prompt_id = pid.into();
        r.workflow = workflow.into();
        r.title = format!("{head}, {subject}");
        r.dimensions = Some(comfy_core::types::Dimensions { width: w, height: h });
        r.created = base.created + 60_000 * (n as u64 + 1);
        r.duration_secs = Some(3.1 + n as f64);
        s.results.insert(0, std::sync::Arc::new(r.clone()));
        s.render_demo_take(&r, 20 + n * 3);
    }
    s.invalidate_takes();
    s.select_workflow("srv-krea2-ollie");
    s.note_quick_use("srv-krea2-ollie");
    s.queue.push(state::QueuedJob {
        prompt_id: "cmp-live".into(),
        workflow_name: "Krea2 Sick Ollie - Manga Sketch".into(),
        summary: subject.into(),
        state: comfy_core::jobs::JobState::Running {
            step: 6,
            max: 8,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "cmp-live".into(),
        step: 6,
        max_steps: 8,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
    s.single_view = false;
    s.follow_latest = false;
    s.selected_result_id = Some("demo|cmp-01|9|/cmp-01.png".into());
}

/// The saved comparison profile from a real report: compare on, the docked panel open
/// with All controls, and four workflows where three have a take (portrait, landscape,
/// portrait) and the active one has none yet. Nothing is running.
fn scene_compare_four(s: &mut StudioApp) {
    scene_compare_mix(s, &[(1664, 2432), (2496, 1680), (1248, 1824)]);
}

/// The compare fixture with one take per listed size, each on its own workflow, and the
/// active workflow left empty when there is room for it. Shared by the four-cell scenes
/// and the layout tests.
fn scene_compare_mix(s: &mut StudioApp, sizes: &[(u32, u32)]) {
    if s.demo_mode {
        s.enter_demo();
    }
    s.appearance = AppearanceMode::Dark;
    scene_server_workflows(s);
    // A subject no demo take shares, so the stage holds only this fixture's takes.
    let subject = "1girl, solo, sun hat, white sundress, reading a book on the beach";
    let base = s.results.iter().find(|r| r.prompt_id == "run-02").map(|r| (**r).clone());
    let Some(base) = base else { return };
    let workflows = [
        "Anima Aesthetic v1.1 - Beach",
        "Krea2 Sick Ollie - Manga Sketch",
        "One Obsession Anima v5 Turbo - Beach",
        "JANIMA Anima - BunnySlop HiRes",
    ];
    for (n, (w, h)) in sizes.iter().copied().enumerate().take(workflows.len()) {
        let pid = format!("mix-{n:02}");
        let mut r = base.clone();
        r.id = format!("demo|{pid}|9|/{pid}.png");
        r.prompt_id = pid;
        r.workflow = workflows[n].into();
        r.title = format!("masterpiece, best quality, {subject}");
        r.dimensions = Some(comfy_core::types::Dimensions { width: w, height: h });
        r.created = base.created + 60_000 * (n as u64 + 1);
        r.duration_secs = Some(3.1 + n as f64 * 1.6);
        s.results.insert(0, std::sync::Arc::new(r.clone()));
        s.render_demo_take(&r, 20 + n * 3);
    }
    s.invalidate_takes();
    // The active workflow has made nothing yet, so it is the empty slot.
    s.select_workflow("srv-janima-clean");
    s.prompt_edit.replace_text(&format!("masterpiece, best quality, {subject}"));
    s.queue.clear();
    s.run_phase = ActiveRunPhase::Idle;
    s.single_view = false;
    s.panel_feed = true;
    s.panel_single = true;
    s.panel_controls_open = true;
    s.follow_latest = false;
    s.selected_result_id = Some("demo|mix-00|9|/mix-00.png".into());
}

/// The switcher scene with One Obsession on the real Turbo hires shape: both passes
/// euler, simple, CFG 1, 10 steps at 1.0 then a 1.5x bislerp latent upscale and 5 steps
/// at 0.4. The draft matches the Turbo lead, so Advanced offers its preset choices.
fn scene_create_preset(s: &mut StudioApp) {
    scene_switcher(s);
    let id = "srv-one-obsession";
    let Ok(prompt) = serde_json::from_value::<comfy_core::types::Prompt>(serde_json::json!({
        "71": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_06b_base.safetensors", "type": "stable_diffusion"}},
        "72": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
        "74": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
        "75": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "worst quality, low quality, blurry"}},
        "76": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["74", 0], "seed": 11, "steps": 10, "cfg": 1, "sampler_name": "euler", "scheduler": "simple", "denoise": 1}},
        "77": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "masterpiece, best quality, 1girl, solo, beach, sunset"}},
        "78": {"class_type": "UNETLoader", "inputs": {"unet_name": "One obsession_animaV5turbo.safetensors", "weight_dtype": "default"}},
        "82": {"class_type": "SaveImage", "inputs": {"images": ["93", 0], "filename_prefix": "ComfyStudio"}},
        "91": {"class_type": "LatentUpscaleBy", "inputs": {"samples": ["76", 0], "upscale_method": "bislerp", "scale_by": 1.5}},
        "92": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["91", 0], "seed": 11, "steps": 5, "cfg": 1, "sampler_name": "euler", "scheduler": "simple", "denoise": 0.4}},
        "93": {"class_type": "VAEDecode", "inputs": {"samples": ["92", 0], "vae": ["72", 0]}}
    })) else {
        return;
    };
    for class in ["CLIPLoader", "VAELoader", "UNETLoader", "LatentUpscaleBy", "VAEDecode", "SaveImage"] {
        s.definitions.entry(class.into()).or_default();
    }
    // The demo server lists the Turbo file, so Generate is live as on a real server.
    if let Some(serde_json::Value::Array(files)) = s
        .definitions
        .get_mut("UNETLoader")
        .and_then(|d| d.input.required.get_mut("unet_name"))
        .and_then(|spec| spec.get_mut(0))
    {
        let turbo = serde_json::json!("One obsession_animaV5turbo.safetensors");
        if !files.contains(&turbo) {
            files.push(turbo);
        }
    }
    let Some(slot) = s.workflows.iter_mut().find(|w| w.id == id) else {
        return;
    };
    slot.prompt = prompt;
    // A saved server copy, the way a real load records it, so Reset and Restore work.
    slot.server = Some("http://demo-server.test:8188".into());
    slot.bypassed.clear();
    slot.pinned.clear();
    let w = slot.clone();
    s.prompt_templates.insert(id.into(), state::PromptTemplate::of(&w.prompt));
    s.select_workflow(id);
    s.capture_baseline(&w);
    s.graph_revision = s.graph_revision.wrapping_add(1);
    // The route was worked out for the graph this scene replaced.
    s.route_cache.get_mut().clear();
    s.open_chip = Some("settings".into());
    s.chip_anchor = None;
}

/// The preset scene after a tap on er_sde: both passes changed in the draft, the saved
/// copy unchanged, and the change chip by Generate.
fn scene_create_preset_applied(s: &mut StudioApp) {
    scene_create_preset(s);
    s.apply_preset_choice("turbo-er_sde");
}

/// The preset scene opened from the docked Create panel's Preset row. The row sits
/// below the fold of a short window, so the scene scrolls the panel until the row
/// shows, as a person does before clicking it.
fn scene_create_preset_docked(s: &mut StudioApp) {
    scene_create_preset(s);
    s.panel_feed = true;
    s.panel_single = true;
    s.chip_anchor = Some("chip-preset".into());
    s.reveal_key = Some("chip-preset-row".into());
}

/// The preset scene with the first pass moved off the lead (12 steps): no choices, the
/// plain per-pass fields only.
fn scene_create_preset_unmatched(s: &mut StudioApp) {
    scene_create_preset(s);
    s.update_control_value("76", "steps", serde_json::json!(12));
}

/// The docked Create panel the way a saved Windows profile opens it: the comparison
/// canvas (or Single), the panel docked in both hosts, idle, with All controls open or
/// closed. JANIMA BunnySlop carries an active LoRA and saved Avoid text.
fn scene_create_panel(s: &mut StudioApp, controls_open: bool, single: bool) {
    scene_switcher(s);
    scene_create_panel_profile(s, controls_open, single);
}

/// The panel profile over the two-pass One Obsession Turbo draft.
fn scene_create_panel_passes(s: &mut StudioApp) {
    scene_create_preset(s);
    s.open_chip = None;
    scene_create_panel_profile(s, true, false);
}

fn scene_create_panel_profile(s: &mut StudioApp, controls_open: bool, single: bool) {
    s.queue.clear();
    s.run_phase = ActiveRunPhase::Idle;
    s.auto_queue = false;
    s.single_view = single;
    s.panel_feed = true;
    s.panel_single = true;
    s.panel_details = false;
    s.panel_controls_open = controls_open;
    if let Some(wf) = s.active_workflow().cloned() {
        s.capture_baseline(&wf);
        s.graph_revision = s.graph_revision.wrapping_add(1);
    }
}

/// The live feed with the real workflow names in the switcher.
fn scene_switcher(s: &mut StudioApp) {
    scene_studio_live(s);
    scene_server_workflows(s);
}

/// The switcher scene with the draft edited away from the saved workflow (steps and the
/// LoRA strength) and the change details open.
fn scene_create_changes(s: &mut StudioApp) {
    scene_switcher(s);
    // The fixture's workflows come from no server, so record the loaded copy as saved
    // the way a real load does, then edit the draft.
    if let Some(wf) = s.active_workflow().cloned() {
        s.capture_baseline(&wf);
        s.graph_revision = s.graph_revision.wrapping_add(1);
        let controls = s.controls(&wf);
        if let Some(c) = controls.iter().find(|c| c.key == "steps") {
            let steps = c.value.as_u64().unwrap_or(20) + 6;
            let (node, key) = (c.node_id.clone(), c.key.clone());
            s.update_control_value(&node, &key, serde_json::json!(steps));
        }
        if let Some((node, _, strength, _)) = s.workflow_loras(&wf).first().cloned() {
            s.update_control_value(&node, "strength_model", serde_json::json!(strength + 0.15));
        }
    }
    s.open_chip = Some("changes".into());
    s.chip_anchor = None;
}

/// Every job state on the feed at once: running, two waiting, one failed, one stopped.
fn scene_studio_states(s: &mut StudioApp) {
    use comfy_core::jobs::{JobFailure, JobState};
    scene_studio_live(s);
    let prompt = s
        .active_workflow()
        .map(|w| w.prompt.clone())
        .unwrap_or_default();
    for id in ["queued-01", "queued-02"] {
        s.queue.push(state::QueuedJob {
            prompt_id: id.into(),
            workflow_name: "Anima Portrait + LoRA".into(),
            prompt: prompt.clone(),
            ..Default::default()
        });
    }
    s.settle(state::QueuedJob {
        prompt_id: "stopped-01".into(),
        workflow_name: "Anima Portrait + LoRA".into(),
        prompt: prompt.clone(),
        state: JobState::Cancelled,
        ..Default::default()
    });
    s.settle(state::QueuedJob {
        prompt_id: "failed-01".into(),
        workflow_name: "Anima Portrait + LoRA".into(),
        prompt,
        state: JobState::Failed(JobFailure {
            title: "Ran out of GPU memory".into(),
            hint: "Try a smaller size or fewer images at once.".into(),
            node: Some("VAE Decode".into()),
            raw: "CUDA out of memory.".into(),
        }),
        ..Default::default()
    });
}

fn scene_studio_light(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Light;
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
}

fn scene_studio_sidebar(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.sidebar.set_open(true);
}

fn scene_node_graph(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::Graph;
    s.inspector.set_open(false);
}

fn scene_gallery(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Gallery;
}

/// The Workflows page with a representative library: six workflows of the person's own
/// (server, imported and a recipe, a long name, one waiting on a node, one with no take
/// yet), two pinned, one active, beside the built-in ones.
fn scene_workflows_library(s: &mut StudioApp) {
    use comfy_core::types::{MediaKind, WorkflowSource};
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Workflows;
    let starter = |id: &str| s.workflows.iter().find(|w| w.id == id).cloned();
    let mut own = Vec::new();
    let anima = comfy_core::workflows::anime_lora_workflow();
    let mut eros = anima.clone();
    eros.id = "scene-wf-eros".into();
    eros.name = "10Eros Max Beta 7 - Two Pass".into();
    eros.server_file = Some("workflows/10Eros Max Beta 7 - Two Pass.json".into());
    own.push(eros);
    if let Some(mut w) = starter("starter-krea2-create").or_else(|| starter("starter-h3-create")) {
        w.id = "scene-wf-krea".into();
        w.name = "Krea 2 split passes with hires fix and a face detailer for long portrait sessions".into();
        w.source = WorkflowSource::Imported;
        own.push(w);
    }
    let mut recipe = anima.clone();
    recipe.id = "scene-wf-recipe".into();
    recipe.name = "Soft window light portrait".into();
    recipe.source = WorkflowSource::Preset;
    own.push(recipe);
    if let Some(mut w) = starter("starter-upscale") {
        w.id = "scene-wf-upscale".into();
        w.name = "Upscale 4x anime".into();
        w.source = WorkflowSource::Server;
        own.push(w);
    }
    let mut inks = anima.clone();
    inks.id = "scene-wf-inks".into();
    inks.name = "Comic panel inks".into();
    inks.source = WorkflowSource::Imported;
    if let Some(node) = inks.prompt.get_mut("6") {
        node.class_type = "ComicInkDecode".into();
    }
    own.push(inks);
    s.workflows.retain(|w| !own.iter().any(|o| o.id == w.id));
    s.workflows.extend(own);
    s.quick_pins = vec!["scene-wf-eros".into(), "starter-anima".into()];
    s.select_workflow("scene-wf-eros");
    // Latest takes of the person's own workflows. They are not demo stand-ins, so they
    // cover their workflow; Upscale 4x anime and Comic panel inks have none yet.
    let template = s
        .results
        .iter()
        .filter(|r| r.media == MediaKind::Image && !r.animated)
        .map(|r| r.as_ref().clone())
        .collect::<Vec<_>>();
    for (i, name) in [
        "10Eros Max Beta 7 - Two Pass",
        "Anima Portrait + LoRA",
        "Krea 2 split passes with hires fix and a face detailer for long portrait sessions",
        "Soft window light portrait",
    ]
    .into_iter()
    .enumerate()
    {
        let Some(mut r) = template.get(i % template.len().max(1)).cloned() else {
            break;
        };
        r.prompt_id = format!("scene-wf-{i}");
        r.workflow = name.into();
        // Drawn like the demo take it copies, which renders first from the list's end.
        r.parent = Some(r.id.clone());
        r.action = comfy_core::types::ActionKind::Create;
        r.id = format!("scene|wf-{i}|7|/wf_{i}.png");
        r.created += 1_000 + i as u64;
        s.results.insert(0, std::sync::Arc::new(r));
    }
    s.invalidate_takes();
}

fn scene_manager(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Manager;
    s.manager_section = ManagerSection::Extensions;
}

fn scene_server(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Server;
}

fn scene_studio_fullscreen(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.viewer_fullscreen = true;
    s.follow_latest = true;
    s.queue.push(state::QueuedJob {
        prompt_id: "live-fs-01".into(),
        workflow_name: "Anima Portrait + LoRA".into(),
        summary: "1girl, solo, observatory dome, starlight, brass telescope".into(),
        state: comfy_core::jobs::JobState::Running {
            step: 16,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "live-fs-01".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
}

fn scene_illustration(s: &mut StudioApp) {
    scene_studio_empty(s);
    s.appearance = AppearanceMode::Light;
    s.prompt_edit.replace_text("watercolor, fine pencil lines");
    s.show_sheet(true);
    for (i, tags) in [
        (0, "botanist, round glasses"),
        (1, "linen apron, rolled sleeves"),
        (2, "leaning on a railing"),
        (4, "gentle smile"),
        (5, "waist up, three-quarter view"),
        (6, "sketching a rare orchid"),
        (7, "Victorian greenhouse"),
        (8, "trailing vines and ferns"),
        (9, "soft morning light"),
    ] {
        s.choose_asset(i, tags.into());
    }
    s.sheet.random[2] = true;
    s.sheet.random[8] = true;
}

fn scene_studio_empty(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.results.clear();
    s.invalidate_takes();
    s.selected_result_id = None;
}

fn scene_studio_tune(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.tune_drawer_open = true;
}

fn scene_studio_chip(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.open_chip = Some("size".into());
}

fn scene_studio_settings(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.open_chip = Some("settings".into());
}

const SCENES: &[(&str, fn(&mut StudioApp))] = &[
    ("studio-vary", scene_vary),
    ("studio-animate", |s| {
        scene_arm(s, comfy_core::types::ActionKind::Animate, "run-05");
        scene_select(s, "run-07");
        s.demo_group = s.selected_result_id.iter().cloned().collect();
        s.demo_frame = 8;
        s.update_demo_frames()
    }),
    ("studio-compare", |s| {
        scene_tray(s, &["run-04", "run-05"]);
        compare::open(s)
    }),
    ("studio-tray", |s| {
        scene_tray(s, &["run-04", "run-05", "run-07"])
    }),
    ("studio-detail", |s| {
        scene_server_workflows(s);
        scene_select(s, "run-05");
        s.viewer_fullscreen = true;
        s.follow_latest = false
    }),
    ("studio-actions-light", |s| {
        scene_vary(s);
        s.appearance = AppearanceMode::Light
    }),
    ("icon-sheet", |s| s.icon_sheet = true),
    ("studio-live", scene_studio_live),
    ("studio-states", scene_studio_states),
    ("studio-drop", |s| {
        scene_studio_live(s);
        s.drop_hover = true;
        s.drop_zone = Some(comfy_core::types::ActionKind::Edit)
    }),
    ("studio-states-light", |s| {
        scene_studio_states(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-light", scene_studio_light),
    ("studio-rail", |s| {
        scene_studio_live(s);
        s.rail_open = true
    }),
    ("studio-rail-light", |s| {
        scene_studio_live(s);
        s.rail_open = true;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-single", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.auto_queue = true
    }),
    ("studio-panel", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.auto_queue = true
    }),
    ("studio-panel-light", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.auto_queue = true;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-split", |s| {
        scene_studio_split(s);
    }),
    ("studio-split-open", |s| {
        scene_studio_split(s);
        s.panel_style_open = true;
        s.style_edit.replace_text("@mel, masterpiece, best quality, flat color, lineart");
        s.sync_prompt_edits_to_workflow();
    }),
    ("studio-split-light", |s| {
        scene_studio_split(s);
        s.panel_style_open = true;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-panel-details", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.panel_details = true
    }),
    ("studio-viewer-panel", |s| {
        scene_studio_fullscreen(s);
        s.panel_viewer = true;
        s.panel_details = false;
        // The panel shows the settings of the take on screen, as opening the viewer does.
        if let Some(id) = viewer::shown(s).res.map(|r| r.id.clone()) {
            s.viewer_shows_take(&id)
        }
    }),
    ("studio-viewer-loading", |s| {
        // A take whose fetch is genuinely in flight while a run goes on: no
        // art anywhere, the in-flight mark the fetch path sets, an active
        // run at step 16 of 24, and the panel docked beside it.
        scene_studio_fullscreen(s);
        s.queue.clear();
        s.queue.push(state::QueuedJob {
            prompt_id: "viewer-loading-run".into(),
            workflow_name: "Text to image".into(),
            state: comfy_core::jobs::JobState::Running {
                step: 16,
                max: 24,
                node: Some("5".into()),
            },
            ..Default::default()
        });
        s.run_phase = ActiveRunPhase::Running {
            prompt_id: "viewer-loading-run".into(),
            step: 16,
            max_steps: 24,
            node_id: Some("5".into()),
            started_at: 0.,
        };
        s.live_preview_image = None;
        s.connection = comfy_core::types::ConnectionState::Connected;
        s.follow_latest = false;
        if let Some(id) = s.results.first().map(|r| r.id.clone()) {
            scene_clear_take_art(s, &id);
            s.fetching_assets.insert(id.clone());
            s.selected_result_id = Some(id);
        }
        s.panel_viewer = true;
        s.panel_details = false
    }),
    ("studio-offline", |s| {
        // 661-take shape at demo scale: disconnected, selected take uncached.
        scene_studio_live(s);
        s.queue.clear();
        s.run_phase = ActiveRunPhase::Idle;
        s.single_view = true;
        s.demo_mode = false;
        s.connection = comfy_core::types::ConnectionState::Disconnected;
        s.follow_latest = false;
        if let Some(id) = s.results.first().map(|r| r.id.clone()) {
            scene_clear_take_art(s, &id);
            s.selected_result_id = Some(id);
        }
    }),
    ("studio-stage-failed", |s| {
        scene_switcher(s);
        s.queue.clear();
        s.run_phase = ActiveRunPhase::Idle;
        s.single_view = true;
        s.connection = comfy_core::types::ConnectionState::Connected;
        s.follow_latest = false;
        if let Some(id) = s.results.first().map(|r| r.id.clone()) {
            scene_clear_take_art(s, &id);
            s.asset_retry.insert(id.clone(), (5, s.clock + 30.0));
            s.selected_result_id = Some(id);
        }
    }),
    ("studio-feed-panel", |s| {
        scene_studio_live(s);
        s.single_view = false;
        s.panel_feed = true
    }),
    ("studio-inspect", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.inspect = true
    }),
    ("studio-compact", |s| {
        scene_switcher(s);
        s.single_view = true;
        s.auto_queue = true
    }),
    ("studio-minimum", |s| {
        scene_switcher(s);
        s.single_view = true;
        s.auto_queue = true
    }),
    ("studio-minimum-light", |s| {
        scene_switcher(s);
        s.single_view = true;
        s.auto_queue = true;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-viewer-minimum", |s| {
        scene_studio_fullscreen(s);
        scene_server_workflows(s);
        s.panel_viewer = true
    }),
    ("studio-upscale", |s| {
        scene_studio_live(s);
        s.finishes.insert("starter-anima".into(), comfy_core::finish::Finish::Upscale);
    }),
    ("studio-switcher", scene_switcher),
    ("studio-create-compare", scene_create_compare),
    ("studio-create-compare-light", |s| {
        scene_create_compare(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-compact", scene_create_compare),
    ("studio-compare-four", scene_compare_four),
    ("studio-compare-four-light", |s| {
        scene_compare_four(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-compare-four-nopanel", |s| {
        scene_compare_four(s);
        s.panel_feed = false
    }),
    ("studio-compare-four-nopanel-light", |s| {
        scene_compare_four(s);
        s.panel_feed = false;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-compare-four-single", |s| {
        scene_compare_four(s);
        s.single_view = true
    }),
    ("studio-compare-four-single-light", |s| {
        scene_compare_four(s);
        s.single_view = true;
        s.appearance = AppearanceMode::Light
    }),
    ("studio-compare-two", |s| {
        scene_compare_mix(s, &[(1664, 2432)]);
    }),
    ("studio-compare-wide", |s| {
        scene_compare_mix(s, &[(2496, 1680), (1920, 1080), (1024, 1024)]);
    }),
    ("studio-create-one", |s| {
        scene_create_compare(s);
        s.single_view = true;
        s.panel_single = false
    }),
    // A run underway with no step previews from the server: the last finished take
    // stays on the stage, unobstructed, until the new one lands.
    ("studio-generating-quiet", |s| {
        scene_create_compare(s);
        s.single_view = true;
        s.panel_single = false;
        s.follow_latest = true;
        s.live_preview = true;
        s.live_preview_image = None;
        s.selected_result_id = s.results.first().map(|r| r.id.clone());
        s.run_phase = ActiveRunPhase::Running {
            prompt_id: "cmp-live".into(),
            step: 6,
            max_steps: 8,
            node_id: Some("5".into()),
            started_at: 1.0,
        };
        s.clock = 30.0
    }),
    ("studio-switcher-light", |s| {
        scene_switcher(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-switcher-more", |s| {
        scene_switcher(s);
        s.open_chip = Some("quick-more".into());
        s.chip_anchor = None
    }),
    // One picture with the workflow chooser open over it.
    ("studio-create-picker", |s| {
        scene_switcher(s);
        s.open_chip = Some("workflow".into());
        s.chip_anchor = None
    }),
    ("studio-create-picker-light", |s| {
        scene_switcher(s);
        s.appearance = AppearanceMode::Light;
        s.open_chip = Some("workflow".into());
        s.chip_anchor = None
    }),
    // An edited draft with the change details open by Generate.
    ("studio-create-changes", scene_create_changes),
    ("studio-create-changes-light", |s| {
        scene_create_changes(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-preset", scene_create_preset),
    ("studio-create-preset-light", |s| {
        scene_create_preset(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-preset-applied", scene_create_preset_applied),
    ("studio-create-preset-applied-light", |s| {
        scene_create_preset_applied(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-preset-docked", scene_create_preset_docked),
    ("studio-create-preset-docked-light", |s| {
        scene_create_preset_docked(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-preset-unmatched", scene_create_preset_unmatched),
    // The docked Create panel on a saved profile: Compare or Single, All controls
    // closed or open, dark and light, and the two-pass draft with controls open.
    ("studio-create-panel", |s| scene_create_panel(s, false, false)),
    ("studio-create-panel-light", |s| {
        scene_create_panel(s, false, false);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-panel-all", |s| scene_create_panel(s, true, false)),
    ("studio-create-panel-all-light", |s| {
        scene_create_panel(s, true, false);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-panel-single", |s| scene_create_panel(s, true, true)),
    ("studio-create-panel-passes", scene_create_panel_passes),
    ("studio-create-panel-passes-light", |s| {
        scene_create_panel_passes(s);
        s.appearance = AppearanceMode::Light
    }),
    ("studio-create-advanced", |s| {
        scene_switcher(s);
        s.open_chip = Some("settings".into());
        s.chip_anchor = None
    }),
    ("studio-switcher-panel", |s| {
        scene_switcher(s);
        s.single_view = true;
        s.auto_queue = true
    }),
    ("studio-lora", |s| {
        scene_switcher(s);
        s.open_chip = Some("lora".into())
    }),
    ("studio-lora-light", |s| {
        scene_switcher(s);
        s.appearance = AppearanceMode::Light;
        s.open_chip = Some("lora".into())
    }),
    ("studio-lora-off", |s| {
        scene_switcher(s);
        s.toggle_lora("8")
    }),
    ("studio-sidebar", scene_studio_sidebar),
    ("studio-fullscreen", scene_studio_fullscreen),
    ("studio-fullscreen-prompt", |s| {
        scene_studio_fullscreen(s);
        s.panel_viewer = true;
        s.panel_details = false
    }),
    ("studio-fullscreen-tune", |s| {
        scene_studio_fullscreen(s);
        s.panel_viewer = true;
        s.panel_details = false;
        s.panel_controls_open = true
    }),
    ("studio-model-picker", |s| {
        scene_studio_live(s);
        s.single_view = true;
        s.open_chip = Some("model-only".into());
        s.chip_anchor = Some("chip-model".into())
    }),
    ("studio-illustration", scene_illustration),
    ("studio-illustration-dark", |s| {
        scene_illustration(s);
        s.appearance = AppearanceMode::Dark;
    }),
    ("studio-assets", |s| {
        scene_illustration(s);
        s.sheet.browse(1);
    }),
    ("studio-empty", scene_studio_empty),
    ("studio-empty-light", |s| {
        scene_studio_empty(s);
        s.appearance = AppearanceMode::Light;
    }),
    ("server-light", |s| {
        scene_server(s);
        s.appearance = AppearanceMode::Light;
    }),
    ("studio-tune", scene_studio_tune),
    ("studio-chip", scene_studio_chip),
    ("studio-model", |s| {
        scene_studio_chip(s);
        s.open_chip = Some("model".into());
        s.quality = comfy_core::models::Quality::Draft
    }),
    ("studio-settings", scene_studio_settings),
    ("settings-updates", |s| {
        scene_studio_live(s);
        s.settings_open = true;
        s.update_last_checked = Some(updates::unix_now() - 25 * 60);
        s.update_status = updates::UpdateStatus::scene_ready(updates::installed_build().max(45) + 1);
    }),
    ("studio-update-ready", |s| {
        scene_studio_live(s);
        s.update_status = updates::UpdateStatus::scene_ready(updates::installed_build().max(45) + 1);
    }),
    ("node-graph", scene_node_graph),
    ("gallery", scene_gallery),
    ("gallery-empty", |s| {
        scene_gallery(s);
        s.results.clear()
    }),
    ("models", |s| {
        scene_manager(s);
        s.manager_section = ManagerSection::Models
    }),
    ("workflows", |s| {
        s.appearance = AppearanceMode::Dark;
        s.page = Page::Workflows
    }),
    ("workflows-library", scene_workflows_library),
    ("workflows-library-light", |s| {
        scene_workflows_library(s);
        s.appearance = AppearanceMode::Light
    }),
    ("workflows-library-search", |s| {
        scene_workflows_library(s);
        s.workflow_search.replace_text("anima");
    }),
    ("workflows-starters", |s| {
        s.appearance = AppearanceMode::Dark;
        s.page = Page::Workflows;
        s.workflows.retain(|w| w.source == comfy_core::types::WorkflowSource::Starter);
    }),
    ("manager", scene_manager),
    ("server", scene_server),
    // Matched before and after fixtures, the same on every build (see qa_fixtures.rs).
    ("qa-create-compare", qa_fixtures::create_compare),
    ("qa-focus", scene_focus),
    ("qa-focus-panel", |s| {
        scene_focus(s);
        s.inspect_panel = true;
        s.panel_avoid_open = true;
    }),
    ("qa-create-compare-light", |s| {
        qa_fixtures::create_compare(s);
        s.appearance = AppearanceMode::Light
    }),
    // The title strip's states on the Create fixture: a real server idle, offline,
    // mid-run and failed, and the Mac window with its sidebar hidden. They render in the
    // demo workspace and leave it after setup (`topbar_server_state`), with no client,
    // so no scene ever reaches a server.
    ("qa-topbar-connected", qa_fixtures::create_compare),
    ("qa-topbar-connected-light", |s| {
        qa_fixtures::create_compare(s);
        s.appearance = AppearanceMode::Light
    }),
    ("qa-topbar-offline", qa_fixtures::create_compare),
    ("qa-topbar-offline-light", |s| {
        qa_fixtures::create_compare(s);
        s.appearance = AppearanceMode::Light
    }),
    ("qa-topbar-running", |s| {
        qa_fixtures::create_compare(s);
        scene_topbar_running(s);
    }),
    ("qa-topbar-failed", |s| {
        qa_fixtures::workflows_library(s);
        s.run_phase = ActiveRunPhase::Failed {
            message: "Out of memory on the GPU".into(),
        };
    }),
    ("qa-topbar-sidebar-hidden", |s| {
        qa_fixtures::create_compare(s);
        s.mac_sidebar_hidden = true;
    }),
    ("qa-workflows", qa_fixtures::workflows_library),
    ("qa-workflows-light", |s| {
        qa_fixtures::workflows_library(s);
        s.appearance = AppearanceMode::Light
    }),
];
/// The `qa-topbar-` scenes as a real server would leave them: out of the demo workspace,
/// connected or offline. The client goes first, so nothing can reach a server.
fn topbar_server_state(s: &mut StudioApp, scene: &str) {
    use comfy_core::types::ConnectionState;
    let connection = match scene {
        "qa-topbar-connected" | "qa-topbar-connected-light" | "qa-topbar-running"
        | "qa-topbar-failed" => ConnectionState::Connected,
        "qa-topbar-offline" | "qa-topbar-offline-light" => ConnectionState::Disconnected,
        _ => return,
    };
    s.client = None;
    // Both flags, so the first poll does not take the flip for a settings change.
    s.demo_mode = false;
    s.last_demo_mode = false;
    s.connection = connection;
}

fn scene_focus(s: &mut StudioApp) {
    qa_fixtures::create_compare(s);
    scene_topbar_running(s);
    s.follow_latest = true;
    s.auto_queue = true;
    s.inspect = true;
}

/// A run at step 16 of 24 with two more queued, for the title strip's progress.
fn scene_topbar_running(s: &mut StudioApp) {
    for (i, running) in [(0, true), (1, false), (2, false)] {
        s.queue.push(state::QueuedJob {
            prompt_id: format!("topbar-{i}"),
            workflow_name: "Anima Portrait + LoRA".into(),
            state: if running {
                comfy_core::jobs::JobState::Running {
                    step: 16,
                    max: 24,
                    node: Some("5".into()),
                }
            } else {
                Default::default()
            },
            ..Default::default()
        });
    }
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "topbar-0".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
}

fn scene_select(s: &mut StudioApp, pid: &str) {
    let id = s
        .results
        .iter()
        .find(|r| r.prompt_id == pid)
        .unwrap()
        .id
        .clone();
    s.select_result(&id)
}
fn scene_arm(s: &mut StudioApp, a: comfy_core::types::ActionKind, pid: &str) {
    scene_select(s, pid);
    let id = s.selected_result_id.clone().unwrap();
    s.arm_action(a, &id, false)
}
fn scene_tray(s: &mut StudioApp, ids: &[&str]) {
    for pid in ids {
        let id = s
            .results
            .iter()
            .find(|r| &r.prompt_id == pid)
            .unwrap()
            .id
            .clone();
        s.toggle_compare(&id)
    }
}
fn scene_vary(s: &mut StudioApp) {
    use comfy_core::types::ActionKind;
    scene_arm(s, ActionKind::Vary, "run-04");
    s.queue.push(state::QueuedJob {
        prompt_id: "vary-live".into(),
        workflow_name: "Image variation".into(),
        action: ActionKind::Vary,
        parent: s.source.clone(),
        state: comfy_core::jobs::JobState::Running {
            step: 16,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "vary-live".into(),
        step: 9,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.,
    };
    s.live_preview_image = None;
}

fn setup(s: &mut StudioApp, waker: rune::Waker) {
    s.setup_runtime(waker);
    if let Some(scene) = std::env::args().skip_while(|a| a != "--scene").nth(1)
        && qa_fixtures::is_fixture(&scene)
    {
        qa_fixtures::art_after_setup(s);
    }
    if let Some(scene) = std::env::args().skip_while(|a| a != "--scene").nth(1) {
        topbar_server_state(s, &scene);
    }
    // Headless scenes never reach the network.
    s.auto_update_checks = !std::env::args_os().any(|arg| arg == "--scene");
    if std::env::args_os().any(|arg| arg == "--scene") {
        // The capture can render its only frame before the cache decodes the demo art.
        for image in s.result_images.values() {
            let _ = image.wait();
        }
        if s.page == Page::Workflows {
            s.preload_preset_art();
        }
        // Scene functions run before setup, and setup renders the demo art.
        // The loading and failed fixtures clear that art again here so the
        // captured frame shows the state they name.
        let scene = std::env::args_os()
            .skip_while(|a| a != "--scene")
            .nth(1)
            .map(|a| a.to_string_lossy().into_owned());
        if matches!(
            scene.as_deref(),
            Some("studio-viewer-loading" | "studio-stage-failed" | "studio-offline")
        ) && let Some(id) = s.results.first().map(|r| r.id.clone())
        {
            scene_clear_take_art(s, &id);
            s.selected_result_id = Some(id);
            // `enter_demo` inside the clear empties the queue; the loading
            // fixture names an active run, so arm it again after the clear.
            if scene.as_deref() == Some("studio-viewer-loading") {
                s.queue.clear();
                s.queue.push(state::QueuedJob {
                    prompt_id: "viewer-loading-run".into(),
                    workflow_name: "Anima Portrait + LoRA".into(),
                    state: comfy_core::jobs::JobState::Running {
                        step: 16,
                        max: 24,
                        node: Some("5".into()),
                    },
                    ..Default::default()
                });
                s.run_phase = ActiveRunPhase::Running {
                    prompt_id: "viewer-loading-run".into(),
                    step: 16,
                    max_steps: 24,
                    node_id: Some("5".into()),
                    started_at: 0.,
                };
                s.live_preview_image = None;
            }
        }
    }
}

fn poll(s: &mut StudioApp, now: f64, tx: &mut Tx) -> bool {
    s.poll(now, tx)
}

fn on_focus(s: &mut StudioApp, focused: bool, _tx: &mut Tx) {
    s.window_focused = focused;
}

fn on_visibility(s: &mut StudioApp, visible: bool, _tx: &mut Tx) {
    s.window_visible = visible;
}

fn on_rest(s: &mut StudioApp, _tx: &mut Tx) -> bool {
    s.trim_offscreen_media(false);
    false
}

fn on_memory_warning(s: &mut StudioApp, _tx: &mut Tx) -> bool {
    s.trim_offscreen_media(true);
    false
}

fn rgba_to_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    use std::io::Write;
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    for row in rgba.chunks_exact(w as usize * 4) {
        let _ = encoder.write_all(&[0]); // filter type None
        let _ = encoder.write_all(row);
    }
    let zlib = encoder.finish().expect("in-memory zlib compression");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--export-brand")) {
        let Some(dir) = args.next() else {
            eprintln!("Expected a directory after --export-brand");
            std::process::exit(2)
        };
        if let Err(error) = brand::export(std::path::Path::new(&dir)) {
            eprintln!("Brand export failed: {error}");
            std::process::exit(1)
        }
        return;
    }
    rune::set_app_id("com.kidsseeghosts.comfy-studio");
    #[cfg(not(target_os = "macos"))]
    let icon = include_bytes!("../assets/icons/128x128@2x.png").to_vec();
    #[cfg(target_os = "macos")]
    let icon = brand::mac_runtime_icon();
    let _ = rune::set_app_icon(icon);
    let chrome = Chrome {
        full_size_content: true,
        // On a Mac the traffic lights sit inside the sidebar's top band.
        traffic_lights: platform::mac().then_some(platform::TRAFFIC_LIGHTS),
        drag_regions: true,
    };
    let spec = AppSpec {
        fonts: theme::FONTS,
        families: (theme::FONT_FAMILY, theme::FONT_FAMILY),
        min_size: Some((920.0, 640.0)),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),

        ..AppSpec::new("Comfy Studio", (1440.0, 900.0), StudioApp::init, view)
    };
    let mut titlebar = rune::Titlebar::new(theme::titlebar_height());
    if platform::mac() {
        let (x, y) = platform::TRAFFIC_LIGHTS;
        titlebar = titlebar.traffic_lights(x, y);
    }
    let mut app = App::new(spec)
        .on_modifiers(|s, mods, _| s.alt_held = mods.alt)
        .on_focus(on_focus)
        .on_visibility(on_visibility)
        .on_rest(on_rest)
        .on_memory_warning(on_memory_warning)
        .chrome(chrome)
        .titlebar(titlebar)
        .transparent(platform::translucent())
        .standard_menus();
    for item in menus::items() {
        app = app.menu_item(item);
    }
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use comfy_core::types::SeedMode;
    use rune::{Env, Key, Mods, Runtime};

    #[test]
    fn png_compressed_idat_covers_large_image() {
        use std::io::Read;
        let data = vec![255; 256 * 256 * 4];
        let png = rgba_to_png(256, 256, &data);
        assert!(
            png.len() < 4096,
            "expected compressed PNG, got {} bytes",
            png.len()
        );
        let len = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        let stream = &png[41..41 + len];
        assert_eq!(&png[37..41], b"IDAT");
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(stream)
            .read_to_end(&mut raw)
            .unwrap();
        assert_eq!(raw.len(), 256 * 1025);
        for row in raw.chunks_exact(1025) {
            assert_eq!(row[0], 0);
            assert!(row[1..].iter().all(|b| *b == 255));
        }
    }
    #[test]
    fn milestone_one_loop_runs_in_demo() {
        use comfy_core::types::ActionKind::*;
        let mut rt = test_runtime();
        let mut now = 0.01;
        fn press(rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64) {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        }
        fn finish(rt: &mut Runtime<StudioApp>, now: &mut f64) {
            for _ in 0..120 {
                if rt.state.queue.is_empty() {
                    return;
                }
                *now += 0.15;
                rt.frame(*now);
            }
            panic!("Demo queue did not finish")
        }
        press(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent {
            key: Key::Command('a'),
            mods: Mods {
                cmd: true,
                ..Default::default()
            },
        });
        rt.paste("An ink drawing of a city");
        press(&mut rt, "generate-button", &mut now);
        finish(&mut rt, &mut now);
        let base = rt.state.results[0].id.clone();
        assert_eq!(rt.state.results[0].title, "An ink drawing of a city");
        assert_eq!(rt.state.results[0].action, Create);
        rt.state.select_result(&base);
        press(&mut rt, "tile-vary", &mut now);
        assert_eq!(rt.state.source.as_ref(), Some(&base));
        assert!(!rt.state.queue.is_empty());
        finish(&mut rt, &mut now);
        let variation = rt.state.results[0].clone();
        assert_eq!(variation.action, Vary);
        assert_eq!(variation.parent.as_ref(), Some(&base));
        rt.state.select_result(&variation.id);
        press(&mut rt, "tile-favorite", &mut now);
        assert!(rt.state.favorites.contains(&variation.id));
        press(&mut rt, "tile-animate", &mut now);
        assert_eq!(rt.state.action, Animate);
        assert!(rt.state.queue.is_empty());
        press(&mut rt, "generate-button", &mut now);
        finish(&mut rt, &mut now);
        let clip = &rt.state.results[0];
        assert_eq!(clip.action, Animate);
        assert!(clip.animated);
        assert_eq!(clip.parent.as_ref(), Some(&variation.id));
        // A press on a tile opens the viewer; select directly to reach the tile tools.
        let id = variation.id.clone();
        rt.update(move |s, _| s.select_result(&id));
        press(&mut rt, "tile-compare", &mut now);
        let id = base.clone();
        rt.update(move |s, _| s.select_result(&id));
        press(&mut rt, "tile-compare", &mut now);
        assert!(rt.find("compare-tray").is_some());
        press(&mut rt, "compare-open", &mut now);
        assert!(rt.find("compare-view").is_some());
        assert!(rt.find("compare-diff").is_some());
        assert_eq!(rt.state.tray(), [variation.id.clone(), base.clone()]);
        assert!(matches!(
            rt.state.compare_view.as_ref().unwrap().mode,
            compare::Mode::Split
        ));
        press(&mut rt, "segment-Toggle", &mut now);
        assert!(rt.find("compare-toggle").is_some());
        let space = KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        };
        rt.key(space.clone());
        now += 0.02;
        rt.frame(now);
        assert!(rt.state.compare_view.as_ref().unwrap().space_held);
        rt.key_up(space);
        now += 0.02;
        rt.frame(now);
        assert!(!rt.state.compare_view.as_ref().unwrap().space_held);
        press(&mut rt, "segment-Split", &mut now);
        let (x, y) = rt.find("compare-wipe").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 50., y);
        rt.pointer_up(x + 50., y);
        rt.frame(now + 0.1);
        assert_ne!(rt.state.compare_view.as_ref().unwrap().split, 0.5);
        press(&mut rt, "compare-close", &mut now);
        assert_eq!(rt.state.workspace_mode, WorkspaceMode::App);
        assert!(rt.state.feed_results().any(|r| r.id == base));
        assert!(rt.state.feed_results().any(|r| r.id == variation.id));
        assert!(
            rt.state
                .feed_results()
                .any(|r| r.action == Animate && r.parent.as_ref() == Some(&variation.id))
        );
    }

    #[test]
    fn workflows_switch_from_the_prompt_by_key_or_tab_and_keep_the_subject() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.frame(now);
        let order: Vec<String> = rt.state.quick_workflows().iter().map(|w| w.id.clone()).collect();
        assert!(order.len() >= 2, "{order:?}");
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        click(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("makima, red hair");
        now += 0.1;
        rt.frame(now);
        assert!(rt.state.prompt_edit.focused);

        // Mod+] works while typing in the prompt and keeps the subject.
        let before = rt.state.active_workflow_id.clone();
        rt.key(KeyEvent { key: Key::Command(']'), mods: Mods { cmd: true, ..Default::default() } });
        now += 0.1;
        rt.frame(now);
        assert_ne!(rt.state.active_workflow_id, before);
        assert!(rt.state.prompt_edit.text.ends_with("makima, red hair"), "{}", rt.state.prompt_edit.text);
        assert!(!rt.state.prompt_edit.text.contains(']'), "the bracket was typed");

        // The workflow chooser goes straight back in one pick.
        click(&mut rt, "chip-workflow", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"));
        click(&mut rt, &format!("preset-{before}"), &mut now);
        assert_eq!(rt.state.open_chip, None, "a pick closes the chooser");
        assert_eq!(rt.state.active_workflow_id, before);
        assert!(rt.state.prompt_edit.text.ends_with("makima, red hair"));
    }

    #[test]
    fn the_change_indicator_resets_and_runs_the_saved_copy_once() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.update(|s, _| {
            scene_create_changes(s);
            s.open_chip = None;
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            s.page = Page::Studio;
            s.workspace_mode = WorkspaceMode::App;
        });
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        let summary = rt.state.effective_run_summary();
        assert!(!summary.pristine && !summary.changed_fields.is_empty(), "{summary:?}");

        // The indicator opens the details; Run as saved is off while Generate forever runs.
        click(&mut rt, "chip-changes", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("changes"));
        assert!(rt.find("changes-fields").is_some());
        rt.update(|s, _| s.auto_queue = true);
        assert!(crate::run_summary_ui::run_as_saved_blocker(&rt.state, &rt.state.effective_run_summary()).is_some());
        rt.update(|s, _| s.auto_queue = false);

        // Run as saved queues one run and leaves the draft as it was.
        let draft = rt.state.prompt_edit.text.clone();
        let queued = rt.state.queue.len();
        click(&mut rt, "run-as-saved", &mut now);
        assert_eq!(rt.state.queue.len(), queued + 1, "one run of the saved copy");
        assert_eq!(rt.state.prompt_edit.text, draft);
        assert!(!rt.state.effective_run_summary().pristine, "the draft keeps its edits");

        // Reset to saved puts the draft back.
        rt.update(|s, _| s.open_chip = Some("changes".into()));
        click(&mut rt, "reset-to-saved", &mut now);
        assert!(rt.state.effective_run_summary().pristine);
        assert_eq!(rt.state.open_chip, None);
    }

    #[test]
    fn fast_alone_and_finish_alone_mark_edited_and_reset_from_the_popover() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.update(|s, _| {
            s.select_workflow("starter-anima");
            // Record the loaded copy as saved, as a real load does.
            if let Some(wf) = s.active_workflow().cloned() {
                s.capture_baseline(&wf);
            }
            s.graph_revision = s.graph_revision.wrapping_add(1);
            s.open_chip = None;
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            s.page = Page::Studio;
            s.workspace_mode = WorkspaceMode::App;
            s.panel_single = true;
            s.panel_details = false;
        });
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        rt.frame(now);
        assert!(rt.state.effective_run_summary().pristine, "starts as saved");

        // Fast alone, on the panel quality radio: the indicator leaves
        // Saved and the popover Reset undoes it.
        for _ in 0..6 {
            now += 0.05;
            rt.frame(now);
        }
        let fast = rt
            .elements()
            .into_iter()
            .find(|e| e.label.as_deref() == Some("Fast") && e.role.contains("radio"))
            .expect("Fast radio in the panel");
        let (fx, fy) = (fast.rect[0] + fast.rect[2] / 2.0, fast.rect[1] + fast.rect[3] / 2.0);
        rt.pointer_move(fx, fy);
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        now += 0.1;
        rt.frame(now);
        let summary = rt.state.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft);
        assert!(!summary.pristine, "Fast alone is edited: {summary:?}");
        click(&mut rt, "chip-changes", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("changes"));
        assert!(rt.find("changes-next-run").is_some());
        click(&mut rt, "reset-to-saved", &mut now);
        let summary = rt.state.effective_run_summary();
        assert!(summary.pristine, "Reset clears Fast: {summary:?}");
        assert_eq!(summary.quality, comfy_core::models::Quality::Final);
        assert_eq!(rt.state.open_chip, None);

        // Finish alone, cycled on its chip: same way out.
        click(&mut rt, "chip-upscale", &mut now);
        let summary = rt.state.effective_run_summary();
        assert_ne!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        assert!(!summary.pristine, "Finish alone is edited: {summary:?}");
        click(&mut rt, "chip-changes", &mut now);
        click(&mut rt, "reset-to-saved", &mut now);
        let summary = rt.state.effective_run_summary();
        assert!(summary.pristine, "Reset clears Finish: {summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off);
    }

    #[test]
    fn restore_earlier_draft_works_while_pristine_and_auto_blocks_replay() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.update(|s, _| {
            s.page = Page::Studio;
            s.workspace_mode = WorkspaceMode::App;
            s.open_chip = None;
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            for (id, name) in [("srv-a", "Alpha"), ("srv-b", "Beta")] {
                let mut w = s
                    .workflows
                    .iter()
                    .find(|w| w.id == "starter-anima")
                    .unwrap()
                    .clone();
                w.id = id.into();
                w.name = name.into();
                w.source = comfy_core::types::WorkflowSource::Server;
                w.server = Some("http://srv.test:8188".into());
                w.server_file = Some(format!("workflows/{name}.json"));
                s.workflows.push(w.clone());
                s.capture_baseline(&w);
            }
            s.graph_revision = s.graph_revision.wrapping_add(1);
            s.select_workflow("srv-a");
            // Edits on A that leaving will keep aside: steps and Fast.
            let wf = s.active_workflow().unwrap().clone();
            if let Some(c) = s.controls(&wf).into_iter().find(|c| c.key == "steps") {
                let cur = c.value.as_u64().unwrap_or(20);
                s.update_control_value(&c.node_id, &c.key, serde_json::json!(cur + 6));
            }
            s.set_quality(comfy_core::models::Quality::Draft);
            s.pick_workflow("srv-b");
            s.pick_workflow("srv-a");
        });
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        rt.frame(now);
        let summary = rt.state.effective_run_summary();
        assert!(summary.pristine, "back on A as saved: {summary:?}");
        assert!(rt.state.has_stashed_draft(), "A's edits wait in the stash");

        // The popover offers Restore while pristine; Reset is disabled and a
        // press on it changes nothing.
        click(&mut rt, "chip-changes", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("changes"));
        assert!(rt.find("restore-earlier-draft").is_some(), "Restore offered");
        click(&mut rt, "reset-to-saved", &mut now);
        assert!(rt.state.has_stashed_draft(), "disabled Reset kept the stash");
        assert!(rt.state.effective_run_summary().pristine);

        // Restore brings the earlier edits and the Fast choice back.
        click(&mut rt, "restore-earlier-draft", &mut now);
        assert_eq!(rt.state.open_chip, None);
        let summary = rt.state.effective_run_summary();
        assert!(!summary.pristine, "restored draft is edited: {summary:?}");
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft);
        assert!(!rt.state.has_stashed_draft(), "the stash was consumed");
        // The stashed steps edit is back in the graph.
        let wf = rt.state.active_workflow().unwrap().clone();
        let steps_of = |prompt: &comfy_core::types::Prompt| -> Vec<u64> {
            prompt
                .values()
                .filter_map(|n| n.inputs.get("steps"))
                .filter_map(|v| v.as_u64())
                .collect()
        };
        assert_ne!(
            steps_of(&wf.prompt),
            steps_of(&rt.state.baseline_for(&wf).unwrap().prompt),
            "restored steps differ from saved"
        );

        // With Generate forever on, Run as saved is disabled: pressing it
        // queues nothing.
        rt.update(|s, _| {
            s.auto_queue = true;
            s.open_chip = Some("changes".into());
        });
        rt.frame(now);
        let queued = rt.state.queue.len();
        click(&mut rt, "run-as-saved", &mut now);
        assert_eq!(rt.state.queue.len(), queued, "Auto replay queued nothing");
        assert!(
            crate::run_summary_ui::run_as_saved_blocker(
                &rt.state,
                &rt.state.effective_run_summary()
            )
            .is_some()
        );
    }

    #[test]
    fn pins_reorder_and_a_lora_switches_from_the_composer() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.update(|s, _| {
            scene_server_workflows(s);
            s.page = Page::Studio;
            s.workspace_mode = WorkspaceMode::App;
        });
        rt.frame(now);
        now += 0.1;
        rt.frame(now);
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        // The workflow and its model file are separate chips; no tab row above the prompt.
        assert!(rt.find("chip-workflow").is_some() && rt.find("chip-model").is_some());
        assert!(rt.find("quick-workflows").is_none());
        // The chooser lists the pinned workflows first, in pin order.
        click(&mut rt, "chip-workflow", &mut now);
        let (order, pinned) = crate::workflow_chooser::ordered(&rt.state);
        assert_eq!(pinned, rt.state.quick_pins.len());
        assert_eq!(order[0].id, rt.state.quick_pins[0]);
        for id in ["srv-janima-bunny", "srv-janima-clean", "srv-anima-aesthetic", "srv-krea2-ollie"] {
            assert!(rt.find(&format!("preset-{id}")).is_some(), "{id} shows");
        }
        rt.update(|s, _| s.open_chip = None);

        // The LoRA chip opens the switches; turning BunnySlop off takes its trigger out.
        assert!(rt.state.prompt_edit.text.starts_with("@sl0p, "));
        click(&mut rt, "chip-lora", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("lora"));
        assert!(rt.find("lora-popover").is_some());
        rt.update(|s, _| s.toggle_lora("8"));
        rt.frame(now);
        assert!(!rt.state.prompt_edit.text.contains("@sl0p"), "{}", rt.state.prompt_edit.text);
        rt.update(|s, _| s.open_chip = None);

        // The chooser reorders and unpins favorites.
        click(&mut rt, "chip-workflow", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"));
        click(&mut rt, "quick-pin-left-srv-janima-clean", &mut now);
        assert_eq!(rt.state.quick_pins[0], "srv-janima-clean");
        click(&mut rt, "quick-pin-srv-krea2-ollie", &mut now);
        assert!(!rt.state.quick_pins.contains(&"srv-krea2-ollie".to_string()));
        rt.update(|s, _| s.open_chip = None);

        // A pick switches and keeps the subject under the new head.
        click(&mut rt, "chip-workflow", &mut now);
        click(&mut rt, "preset-srv-janima-clean", &mut now);
        assert_eq!(rt.state.active_workflow_id, "srv-janima-clean");
        assert!(rt.state.prompt_edit.text.starts_with("masterpiece, best quality, amazing quality"));
        assert!(rt.state.prompt_edit.text.ends_with("crisp lineart"));
    }

    #[test]
    fn tag_suggestions_take_a_click_or_the_keyboard() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        let step = |rt: &mut Runtime<StudioApp>, now: &mut f64| {
            *now += 0.1;
            rt.frame(*now);
        };
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        let plain = |key| KeyEvent { key, mods: Mods::default() };
        let fresh = |rt: &mut Runtime<StudioApp>, text: &str, now: &mut f64| {
            click(rt, "positive-prompt-field", now);
            rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
            rt.paste(text);
            *now += 0.1;
            rt.frame(*now);
        };

        // A click on a pill puts that tag in place of the word and keeps typing in the prompt.
        fresh(&mut rt, "rainy night, obser", &mut now);
        let sugs = rt.state.current_tag_suggestions();
        assert!(!sugs.is_empty(), "no suggestions for obser");
        let first = sugs[0].tag.name.replace('_', " ");
        assert!(rt.find("tag-sug-0").is_some());
        click(&mut rt, "tag-sug-0", &mut now);
        let text = rt.state.prompt_edit.text.clone();
        assert!(text.replace('_', " ").contains(&first), "{text}");
        assert!(!text.contains("obser,") && !text.ends_with("obser"), "{text}");
        assert!(rt.state.prompt_edit.focused, "the prompt lost focus");

        // Down moves the highlight, wraps, and Return takes the highlighted pill.
        fresh(&mut rt, "light", &mut now);
        let sugs = rt.state.current_tag_suggestions();
        assert!(sugs.len() >= 2, "need two suggestions for light");
        let second = sugs[1].tag.name.replace('_', " ");
        rt.key(plain(Key::Down));
        step(&mut rt, &mut now);
        assert_eq!(rt.state.tag_index, 1);
        rt.key(plain(Key::Up));
        rt.key(plain(Key::Up));
        assert_eq!(rt.state.tag_index, sugs.len() - 1, "up from the first wraps to the last");
        rt.key(plain(Key::Down));
        rt.key(plain(Key::Down));
        rt.key(plain(Key::Enter));
        step(&mut rt, &mut now);
        let text = rt.state.prompt_edit.text.clone();
        assert!(text.replace('_', " ").starts_with(&second), "{text}");
        assert!(!text.contains('\n'), "Return added a line: {text:?}");

        // Esc puts them away until the prompt changes.
        fresh(&mut rt, "obser", &mut now);
        assert!(!rt.state.current_tag_suggestions().is_empty());
        rt.key(plain(Key::Escape));
        step(&mut rt, &mut now);
        assert!(rt.state.current_tag_suggestions().is_empty());
        assert!(rt.find("tag-sug-0").is_none());
        rt.paste("v");
        step(&mut rt, &mut now);
        assert!(!rt.state.current_tag_suggestions().is_empty(), "typing brings them back");

        // Avoid takes the same pills, clicks and keys, and leaves the prompt alone.
        let prompt_before = rt.state.prompt_edit.text.clone();
        rt.state.show_negative = true;
        step(&mut rt, &mut now);
        click(&mut rt, "negative-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("light");
        step(&mut rt, &mut now);
        let sugs = rt.state.current_tag_suggestions();
        assert!(sugs.len() >= 2, "no suggestions in Avoid");
        let second = sugs[1].tag.name.replace('_', " ");
        assert!(rt.find("tag-sug-0").is_some());
        rt.key(plain(Key::Down));
        rt.key(plain(Key::Tab));
        step(&mut rt, &mut now);
        let neg = rt.state.negative_edit.text.clone();
        assert!(neg.replace('_', " ").starts_with(&second), "{neg}");
        assert_eq!(rt.state.prompt_edit.text, prompt_before);
        rt.paste("obser");
        step(&mut rt, &mut now);
        click(&mut rt, "tag-sug-0", &mut now);
        assert!(rt.state.negative_edit.focused, "Avoid lost focus");
        assert!(!rt.state.negative_edit.text.ends_with("obser"), "{}", rt.state.negative_edit.text);
    }

    /// Matched preset choices through the real Advanced popover: a tap edits the draft
    /// for both passes, Reset to saved and Restore earlier draft both work from the
    /// change details, an off-lead graph offers nothing, and the docked panel opens the
    /// same choices.
    #[test]
    fn matched_preset_applies_resets_and_restores_through_create() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        fn click(rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64) {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        }
        let sampler = |rt: &Runtime<StudioApp>, node: &str| {
            rt.state.draft_prompt().unwrap().prompt[node].inputs["sampler_name"].clone()
        };
        rt.update(|s, _| {
            scene_create_preset(s);
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            s.open_chip = None;
        });
        rt.frame(now);
        assert!(rt.find("preset-choices").is_none(), "nothing is built while Advanced is closed");

        click(&mut rt, "chip-settings", &mut now);
        assert!(rt.find("preset-choice-turbo-er_sde").is_some());
        assert!(rt.find("preset-choice-turbo-euler_ancestral").is_some());
        // Each pass has its own fields.
        assert!(rt.find("settings-pass-76").is_some() && rt.find("settings-pass-92").is_some());
        assert!(rt.find("chip-steps").is_some() && rt.find("chip-steps-92").is_some());
        assert!(rt.find("chip-denoise-92").is_some());
        assert_eq!(sampler(&rt, "76"), serde_json::json!("euler"));

        click(&mut rt, "preset-choice-turbo-er_sde", &mut now);
        assert_eq!(sampler(&rt, "76"), serde_json::json!("er_sde"));
        assert_eq!(sampler(&rt, "92"), serde_json::json!("er_sde"));
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"), "Advanced stays open");
        assert!(rt.state.preset_choices()[0].selected);
        assert!(!rt.state.effective_run_summary().pristine);
        let saved = rt.state.baseline_for(rt.state.active_workflow().unwrap()).unwrap();
        assert_eq!(saved.prompt["76"].inputs["sampler_name"], serde_json::json!("euler"));

        // Reset to saved from the change details.
        rt.update(|s, _| s.open_chip = None);
        click(&mut rt, "chip-changes", &mut now);
        click(&mut rt, "reset-to-saved", &mut now);
        assert_eq!(sampler(&rt, "76"), serde_json::json!("euler"));
        assert_eq!(sampler(&rt, "92"), serde_json::json!("euler"));
        assert!(rt.state.effective_run_summary().pristine);

        // Apply again, leave and come back, then Restore the earlier draft.
        click(&mut rt, "chip-settings", &mut now);
        click(&mut rt, "preset-choice-turbo-euler_ancestral", &mut now);
        assert_eq!(sampler(&rt, "92"), serde_json::json!("euler_ancestral"));
        rt.update(|s, _| {
            s.open_chip = None;
            s.pick_workflow("srv-janima-bunny");
            s.pick_workflow("srv-one-obsession");
        });
        rt.frame(now);
        assert_eq!(sampler(&rt, "76"), serde_json::json!("euler"), "back as saved");
        click(&mut rt, "chip-changes", &mut now);
        click(&mut rt, "restore-earlier-draft", &mut now);
        assert_eq!(sampler(&rt, "76"), serde_json::json!("euler_ancestral"));
        assert_eq!(sampler(&rt, "92"), serde_json::json!("euler_ancestral"));

        // Off the lead: the per-pass fields stay, the choices go.
        rt.update(|s, _| {
            s.open_chip = None;
            s.update_control_value("76", "steps", serde_json::json!(12));
        });
        click(&mut rt, "chip-settings", &mut now);
        assert!(rt.find("preset-choices").is_none());
        assert!(rt.find("settings-pass-92").is_some());
        rt.update(|s, _| {
            s.open_chip = None;
            s.update_control_value("76", "steps", serde_json::json!(10));
        });

        // Docked Create shows a Preset row that opens the same choices.
        rt.update(|s, _| {
            s.panel_feed = true;
            s.panel_single = true;
        });
        rt.frame(now);
        click(&mut rt, "chip-preset", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"));
        assert_eq!(rt.state.chip_anchor.as_deref(), Some("chip-preset"));
        assert!(rt.find("preset-choice-turbo-er_sde").is_some());
    }

    /// The laid-out rect `[x, y, w, h]` of the live element keyed `key`. `scope/key`
    /// picks the one inside the element keyed `scope`, for keys the panel and the
    /// popover share; `scope/~Label` picks the switch labelled `Label` there.
    fn rect_of(rt: &Runtime<StudioApp>, key: &str) -> Option<[f32; 4]> {
        let (scope, key) = key.split_once('/').unwrap_or(("", key));
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && (scope.is_empty() || e.path.contains(scope)))
            .find(|e| match key.strip_prefix('~') {
                Some(label) => e.role == "switch" && e.label.as_deref() == Some(label),
                None => e.key.as_deref() == Some(key),
            })
            // As drawn now, scroll offsets included.
            .map(|e| e.rect)
    }

    fn inside(r: [f32; 4], b: [f32; 4]) -> bool {
        r[0] >= b[0] - 0.5
            && r[1] >= b[1] - 0.5
            && r[0] + r[2] <= b[0] + b[2] + 0.5
            && r[1] + r[3] <= b[1] + b[3] + 0.5
    }

    fn tap_key(rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64) {
        rt.frame(*now);
        let r = rect_of(rt, key).unwrap_or_else(|| panic!("Missing {key}"));
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        *now += 0.1;
        rt.frame(*now);
        *now += 0.05;
        rt.frame(*now);
    }

    /// Wheel over `over` until `key` lies fully inside the rect `clip` gives now, at most
    /// 40 notches. A negative `dy` scrolls further down the content.
    fn wheel_until_inside(
        rt: &mut Runtime<StudioApp>,
        over: &str,
        key: &str,
        clip: impl Fn(&Runtime<StudioApp>) -> [f32; 4],
        dy: f32,
        now: &mut f64,
    ) -> [f32; 4] {
        for _ in 0..40 {
            // Let the wheel's glide settle, so the rect is where a click lands.
            for _ in 0..4 {
                *now += 0.25;
                rt.frame(*now);
            }
            if let Some(r) = rect_of(rt, key)
                && inside(r, clip(rt))
            {
                return r;
            }
            let o = rect_of(rt, over).unwrap_or_else(|| panic!("Missing {over}"));
            rt.wheel(o[0] + o[2] * 0.5, o[1] + o[3] * 0.5, dy);
            *now += 0.05;
            rt.frame(*now);
            *now += 0.3;
            rt.frame(*now);
        }
        panic!("{key} never scrolled inside {:?}: {:?}", clip(rt), rect_of(rt, key));
    }

    /// The docked Preset row at the minimum window size, reached the way a person
    /// reaches it: scroll the panel until the row shows, then click it. The popover
    /// opens beside the panel inside the window, with keyboard focus on the first
    /// choice, at every scroll position of the row and through a resize; it scrolls
    /// to its last control, and its rows take the clicks.
    #[test]
    fn docked_preset_popover_stays_in_the_window_at_the_minimum_size() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.set_viewport((920.0, 640.0), 2.0);
        rt.update(|s, _| {
            scene_create_preset(s);
            s.open_chip = None;
            s.chip_anchor = None;
            s.panel_feed = true;
            s.panel_single = true;
        });
        rt.frame(now);
        let window = [0.0, 0.0, 920.0, 640.0];
        // The panel's scroll area ends where the footer begins.
        let panel_view = |rt: &Runtime<StudioApp>| {
            let footer = rect_of(rt, "panel-footer").expect("docked footer");
            let panel = rect_of(rt, "create-panel").expect("docked panel");
            [panel[0], 0.0, panel[2], footer[1]]
        };
        let row = rect_of(&rt, "chip-preset-row").expect("Preset row");
        assert!(!inside(row, panel_view(&rt)), "the row starts below the fold: {row:?}");

        // Scroll the panel until the row shows, then click it.
        wheel_until_inside(&mut rt, "create-panel", "chip-preset-row", panel_view, -120.0, &mut now);
        tap_key(&mut rt, "chip-preset", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"));
        assert_eq!(rt.state.chip_anchor.as_deref(), Some("chip-preset"));
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some("preset-choice-turbo-er_sde"), "focus lands on the first choice");
        let card = rect_of(&rt, "chip-popover").expect("popover");
        let row = rect_of(&rt, "chip-preset-row").unwrap();
        assert!(inside(card, window), "popover {card:?} leaves the window");
        assert!(card[0] + card[2] <= row[0], "beside the row, not over it: {card:?} {row:?}");
        assert!(inside(row, panel_view(&rt)), "the row stays in view: {row:?}");

        // At the other end of the panel's scroll the row sits higher; still inside.
        rt.update(|s, _| {
            s.open_chip = None;
            s.chip_anchor = None;
        });
        for _ in 0..20 {
            let o = rect_of(&rt, "create-panel").unwrap();
            rt.wheel(o[0] + o[2] * 0.5, o[1] + o[3] * 0.5, -120.0);
            now += 0.35;
            rt.frame(now);
        }
        let high = rect_of(&rt, "chip-preset-row").unwrap();
        assert!(inside(high, panel_view(&rt)), "{high:?}");
        tap_key(&mut rt, "chip-preset", &mut now);
        let card = rect_of(&rt, "chip-popover").unwrap();
        assert!(inside(card, window), "popover {card:?} at row {high:?}");

        // A resize up and back keeps it inside each window.
        for (w, h) in [(1440.0, 900.0), (920.0, 640.0)] {
            rt.set_viewport((w, h), 2.0);
            now += 0.1;
            rt.frame(now);
            now += 0.1;
            rt.frame(now);
            let card = rect_of(&rt, "chip-popover").expect("still open after a resize");
            assert!(inside(card, [0.0, 0.0, w, h]), "popover {card:?} in {w}x{h}");
        }

        // The list scrolls to its last control, which stays inside the card and takes a click.
        let clip = |rt: &Runtime<StudioApp>| rect_of(rt, "settings-scroll").expect("popover list");
        let last = wheel_until_inside(&mut rt, "settings-scroll", "chip-popover/settings-interrupt-generate", clip, -120.0, &mut now);
        assert!(inside(last, window));
        let follow = rt.state.follow_latest;
        let follow_switch = "chip-popover/~Select new takes as they finish";
        let r = wheel_until_inside(&mut rt, "settings-scroll", follow_switch, clip, -120.0, &mut now);
        assert!(inside(r, clip(&rt)));
        tap_key(&mut rt, follow_switch, &mut now);
        assert_eq!(rt.state.follow_latest, !follow, "the last switches take the click");

        // Back up, a choice takes the click and edits both passes.
        wheel_until_inside(&mut rt, "settings-scroll", "preset-choice-turbo-er_sde", clip, 120.0, &mut now);
        tap_key(&mut rt, "preset-choice-turbo-er_sde", &mut now);
        let p = &rt.state.draft_prompt().unwrap().prompt;
        assert_eq!(p["76"].inputs["sampler_name"], serde_json::json!("er_sde"));
        assert_eq!(p["92"].inputs["sampler_name"], serde_json::json!("er_sde"));
    }

    #[test]
    fn prompt_notice_reserves_space_above_the_dock_and_takes_clicks() {
        for viewer in [false, true] {
            let mut rt = test_runtime();
            let mut now = 0.1;
            rt.set_viewport((920.0, 640.0), 2.0);
            rt.update(|s, _| {
                scene_create_panel(s, true, true);
                s.viewer_fullscreen = viewer;
                s.panel_viewer = true;
            });
            settle(&mut rt);
            rt.update(|s, _| {
                s.push_toast(
                    state::NoticeTone::Info,
                    "Kept your prompt",
                    Some(("Use the workflow's prompt".into(), state::NoticeAction::UseWorkflowPrompt)),
                );
            });
            // Wait for the panel's position spring before measuring its painted bounds.
            frames(&mut rt, 30);
            let scope = if viewer { "fullscreen-viewer/" } else { "" };
            let notice = rect_of(&rt, "restore-workflow-prompt").unwrap();
            let panel = rect_of(&rt, &format!("{scope}create-panel")).unwrap();
            let generate = rect_of(&rt, &format!("{scope}generate-button")).unwrap();
            assert!(notice[1] + notice[3] <= panel[1], "{notice:?} overlaps {panel:?}");
            assert!(inside(generate, [0.0, 0.0, 920.0, 640.0]), "{generate:?}");
            tap_key(&mut rt, "restore-workflow-prompt", &mut now);
            assert!(rect_of(&rt, "restore-workflow-prompt").is_none());
        }
    }

    /// The docked footer at the minimum size, with Stop and the change chip showing:
    /// Generate wraps to its own line inside the panel, and Stop and Generate each take
    /// their own click. At 1440 x 900 the wider window shares one line on macOS. On
    /// Windows the longer Ctrl+Enter label wraps even there.
    #[test]
    fn docked_footer_fits_and_takes_clicks_at_the_minimum_size() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        // Saved at 1440 fits one line on macOS. On Windows its longer Ctrl+Enter
        // label wraps too. Edited with Stop, or any state at 920, wraps.
        for (w, h, edited, one_line) in [
            (920.0, 640.0, true, false),
            (920.0, 640.0, false, false),
            (1440.0, 900.0, true, false),
            (1440.0, 900.0, false, cfg!(target_os = "macos")),
        ] {
            rt.set_viewport((w, h), 2.0);
            rt.update(|s, _| {
                scene_create_preset(s);
                s.open_chip = None;
                s.chip_anchor = None;
                s.panel_feed = true;
                s.panel_single = true;
                if edited {
                    // Edited, so the change chip is at its widest.
                    s.update_control_value("92", "steps", serde_json::json!(6));
                }
            });
            now += 0.1;
            rt.frame(now);
            let panel = rect_of(&rt, "create-panel").unwrap();
            assert!(rt.find("chip-changes").is_some() && rt.find("stop-button").is_some());
            for key in ["generate-forever", "stop-button", "chip-changes", "generate-button"] {
                let r = rect_of(&rt, key).unwrap();
                assert!(inside(r, panel), "{key} {r:?} leaves the panel {panel:?} at {w}x{h}");
                assert!(inside(r, [0.0, 0.0, w, h]), "{key} {r:?} leaves {w}x{h}");
            }
            let stop = rect_of(&rt, "stop-button").unwrap();
            let go = rect_of(&rt, "generate-button").unwrap();
            assert_eq!((go[1] - stop[1]).abs() < 1.0, one_line, "{stop:?} {go:?} at {w}x{h}");
            assert!(go[2] >= 120.0, "Generate keeps its label: {go:?}");
        }
        rt.set_viewport((920.0, 640.0), 2.0);
        now += 0.1;
        rt.frame(now);
        tap_key(&mut rt, "stop-button", &mut now);
        assert!(rt.state.queue.is_empty(), "Stop took the click");
        rt.update(|s, _| s.run_phase = ActiveRunPhase::Idle);
        let before = rt.state.queue.len();
        tap_key(&mut rt, "generate-button", &mut now);
        assert!(rt.state.queue.len() > before, "Generate took the click");
    }

    /// While Generate forever runs, the docked preset choices are disabled and say why,
    /// as on the iPhone; its switch in the same popover still turns it off, and then a
    /// choice applies.
    #[test]
    fn preset_choices_wait_while_generate_forever_runs() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.set_viewport((920.0, 640.0), 2.0);
        rt.update(|s, _| {
            scene_create_preset(s);
            s.open_chip = None;
            s.chip_anchor = None;
            s.panel_feed = true;
            s.panel_single = true;
            s.auto_queue = true;
            s.reveal_key = Some("chip-preset-row".into());
        });
        rt.frame(now);
        tap_key(&mut rt, "chip-preset", &mut now);
        assert!(rt.find("preset-blocked").is_some(), "the reason shows");
        let choice = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("preset-choice-turbo-er_sde"))
            .unwrap();
        assert!(choice.disabled);
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_ne!(focused.as_deref(), Some("preset-choice-turbo-er_sde"));
        tap_key(&mut rt, "preset-choice-turbo-er_sde", &mut now);
        let sampler = |rt: &Runtime<StudioApp>| {
            rt.state.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"].clone()
        };
        assert_eq!(sampler(&rt), serde_json::json!("euler"), "no change while it runs");
        // The state refuses it too, with the same reason.
        rt.update(|s, _| assert!(!s.apply_preset_choice("turbo-er_sde")));
        assert_eq!(rt.state.status_banner.as_deref(), rt.state.preset_change_blocker());

        let clip = |rt: &Runtime<StudioApp>| rect_of(rt, "settings-scroll").expect("popover list");
        let forever = "chip-popover/~Generate forever";
        wheel_until_inside(&mut rt, "settings-scroll", forever, clip, -120.0, &mut now);
        tap_key(&mut rt, forever, &mut now);
        assert!(!rt.state.auto_queue, "turning it off stays open");
        let probe = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("preset-choice-turbo-er_sde")).map(|e| (e.disabled, e.rect));
        wheel_until_inside(&mut rt, "settings-scroll", "preset-choice-turbo-er_sde", clip, 120.0, &mut now);
        tap_key(&mut rt, "preset-choice-turbo-er_sde", &mut now);
        assert_eq!(sampler(&rt), serde_json::json!("er_sde"));
    }

    /// The seed words match what Generate submits: one locked seed, a batch that counts
    /// up from it, and Generate forever counting on after each run. Count and Generate
    /// forever each refresh the memoised summary on their own.
    #[test]
    fn seed_labels_match_the_seeds_generate_submits() {
        let mut rt = test_runtime();
        rt.update(|s, _| {
            scene_create_preset(s);
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            s.open_chip = None;
            s.seed_mode = SeedMode::Fixed;
            s.batch_runs = 1;
        });
        rt.frame(0.1);
        let words = |s: &StudioApp| {
            let m = s.effective_run_summary();
            run_summary_ui::seed_text(m.seed_mode, m.fixed_seed, m.run_count, m.auto_queue)
        };
        let seeds = |s: &StudioApp| -> Vec<serde_json::Value> {
            s.queue.iter().map(|j| j.prompt["76"].inputs["seed"].clone()).collect()
        };
        assert_eq!(words(&rt.state), "Fixed 11");

        // Count alone, with no revision bump, refreshes the summary.
        rt.update(|s, _| s.batch_runs = 4);
        assert_eq!(rt.state.effective_run_summary().run_count, 4);
        assert_eq!(words(&rt.state), "11 to 14, one per run");
        assert_eq!(rt.state.run_disabled(), None);
        rt.update(|s, _| s.generate(1.0));
        assert_eq!(seeds(&rt.state), [11, 12, 13, 14].map(|n| serde_json::json!(n)));
        assert_eq!(words(&rt.state), "11 to 14, one per run", "a locked batch starts at 11 again");

        // Generate forever alone refreshes it too, and counts on after each Generate.
        rt.update(|s, _| {
            s.queue.clear();
            s.batch_runs = 1;
            s.auto_queue = true;
        });
        assert!(rt.state.effective_run_summary().auto_queue);
        assert_eq!(words(&rt.state), "11, then +1 each run");
        rt.update(|s, _| s.generate(2.0));
        assert_eq!(seeds(&rt.state), [serde_json::json!(11)]);
        assert_eq!(words(&rt.state), "12, then +1 each run");
        rt.update(|s, _| {
            s.queue.clear();
            s.batch_runs = 2;
        });
        assert_eq!(words(&rt.state), "12 to 13, then counts up");
        rt.update(|s, _| s.generate(3.0));
        assert_eq!(seeds(&rt.state), [12, 13].map(|n| serde_json::json!(n)));
        assert_eq!(words(&rt.state), "14 to 15, then counts up");

        // Increment counts on without Generate forever.
        rt.update(|s, _| {
            s.queue.clear();
            s.auto_queue = false;
            s.seed_mode = SeedMode::Increment;
            s.batch_runs = 1;
        });
        assert_eq!(words(&rt.state), "14, then +1 each run");
        rt.update(|s, _| s.seed_mode = SeedMode::Random);
        assert_eq!(words(&rt.state), "Random each run");

        // The docked Seed row uses the same plan.
        rt.update(|s, _| {
            s.seed_mode = SeedMode::Fixed;
            s.batch_runs = 4;
            s.panel_feed = true;
            s.panel_single = true;
        });
        rt.frame(4.0);
        let label = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("chip-seed") && e.text.is_some())
            .filter_map(|e| e.text)
            .collect::<Vec<_>>();
        assert!(label.iter().any(|t| t == "14 to 17"), "{label:?}");
    }

    /// The floating composer keeps Advanced above its own chip, inside the window.
    #[test]
    fn floating_advanced_still_opens_above_its_chip() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        rt.set_viewport((920.0, 640.0), 2.0);
        rt.update(|s, _| {
            scene_create_preset(s);
            s.open_chip = None;
            s.chip_anchor = None;
            s.panel_feed = false;
            s.panel_single = false;
        });
        // The pill measures its own width, so it settles a frame after the resize.
        for _ in 0..3 {
            now += 0.2;
            rt.frame(now);
        }
        tap_key(&mut rt, "chip-settings", &mut now);
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"));
        assert!(rt.state.chip_anchor.is_none());
        let card = rect_of(&rt, "chip-popover").unwrap();
        let chip = rect_of(&rt, "chip-settings").unwrap();
        assert!(inside(card, [0.0, 0.0, 920.0, 640.0]), "{card:?}");
        assert!(card[1] + card[3] <= chip[1] + 0.5, "above the chip: {card:?} {chip:?}");
        assert!(rt.find("preset-choice-turbo-er_sde").is_some());
    }

    /// The chooser's pin and reorder buttons stay out of the Up and Down walk; the
    /// focused row takes P to pin or unpin and Alt+Up or Alt+Down to move a pin, and
    /// focus stays on that row.
    #[test]
    fn workflow_chooser_pins_and_reorders_from_the_keyboard() {
        let mut rt = test_runtime();
        let focused = |rt: &Runtime<StudioApp>| {
            rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
        };
        let key = |rt: &mut Runtime<StudioApp>, key: Key, alt: bool| {
            rt.key(KeyEvent { key, mods: Mods { alt, ..Default::default() } });
            rt.frame(0.2);
        };
        rt.update(|s, _| {
            scene_switcher(s);
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
            s.panel_single = true;
            s.panel_feed = true;
            s.select_workflow("srv-anima-aesthetic");
        });
        rt.frame(0.1);
        let (x, y) = rt.find("panel-workflow").expect("docked workflow row");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.15);
        assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"));
        assert_eq!(focused(&rt).as_deref(), Some("preset-srv-anima-aesthetic"));
        let pins = rt.state.quick_pins.clone();
        let at = pins.iter().position(|p| p == "srv-anima-aesthetic").expect("pinned in the fixture");
        assert!(at > 0);

        key(&mut rt, Key::Up, true);
        assert_eq!(rt.state.quick_pins.iter().position(|p| p == "srv-anima-aesthetic"), Some(at - 1));
        assert_eq!(focused(&rt).as_deref(), Some("preset-srv-anima-aesthetic"), "focus follows the row");
        key(&mut rt, Key::Down, true);
        assert_eq!(rt.state.quick_pins, pins, "Alt+Down puts it back");

        key(&mut rt, Key::Text("p".into()), false);
        assert!(!rt.state.quick_pins.iter().any(|p| p == "srv-anima-aesthetic"), "P unpins");
        assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"), "the chooser stays open");
        assert_eq!(rt.state.active_workflow_id, "srv-anima-aesthetic", "pinning never picks");
        key(&mut rt, Key::Text("p".into()), false);
        assert!(rt.state.quick_pins.iter().any(|p| p == "srv-anima-aesthetic"), "P pins again");
    }

    /// A graph with one sampler keeps the plain Sampling fields and no pass headings.
    #[test]
    fn a_single_pass_graph_keeps_the_plain_sampling_fields() {
        let mut rt = test_runtime();
        rt.update(|s, _| {
            s.select_workflow("starter-anima");
            s.open_chip = Some("settings".into());
            s.chip_anchor = None;
        });
        rt.frame(0.1);
        assert!(rt.find("chip-steps").is_some());
        assert!(rt.find("settings-sampler-row").is_some());
        assert!(rt.find("preset-choices").is_none());
        let tree = format!("{:?}", rt.find("settings-pass-5"));
        assert_eq!(tree, "None");
    }

    #[test]
    fn generate_forever_keeps_making_pictures_until_turned_off() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        // Runs frames until `done` holds, or fails after a while.
        let until = |rt: &mut Runtime<StudioApp>, now: &mut f64, what: &str, done: &dyn Fn(&StudioApp) -> bool| {
            for _ in 0..400 {
                if done(&rt.state) {
                    return;
                }
                *now += 0.05;
                rt.frame(*now);
            }
            panic!("{what}");
        };
        click(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("A lighthouse in fog");
        // A locked seed counts up while it runs, so every picture is new.
        rt.state.seed_mode = comfy_core::types::SeedMode::Fixed;
        let seed = |rt: &Runtime<StudioApp>| {
            rt.state.active_workflow().and_then(|w| crate::state::take_seed(&w.prompt)).and_then(|v| v.as_u64())
        };
        let first_seed = seed(&rt).expect("the workflow has a seed");

        click(&mut rt, "generate-forever", &mut now);
        assert!(rt.state.auto_queue);
        assert!(!rt.state.queue.is_empty(), "turning it on starts a picture");
        let made = |s: &StudioApp, title: &str| s.results.iter().filter(|r| r.title == title).count();
        until(&mut rt, &mut now, "it stopped after one picture", &|s| made(s, "A lighthouse in fog") >= 3);
        assert!(rt.state.auto_queue);
        assert!(seed(&rt).unwrap() > first_seed, "a locked seed counts up");

        // Typing a new prompt shows up in the next picture.
        click(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("A lighthouse at dawn");
        until(&mut rt, &mut now, "the new prompt never ran", &|s| {
            s.results.iter().any(|r| r.title == "A lighthouse at dawn")
        });

        // Shift-Cmd-Return turns it off; the current picture finishes and nothing follows.
        rt.key(KeyEvent { key: Key::Enter, mods: Mods { cmd: true, shift: true, ..Default::default() } });
        now += 0.05;
        rt.frame(now);
        assert!(!rt.state.auto_queue);
        until(&mut rt, &mut now, "the last picture never finished", &|s| s.queue.is_empty());
        let settled = made(&rt.state, "A lighthouse at dawn");
        for _ in 0..60 {
            now += 0.05;
            rt.frame(now);
        }
        assert!(rt.state.queue.is_empty(), "it kept going after it was turned off");
        assert_eq!(made(&rt.state, "A lighthouse at dawn"), settled);

        // The shortcut turns it back on, and Stop ends it.
        rt.key(KeyEvent { key: Key::Enter, mods: Mods { cmd: true, shift: true, ..Default::default() } });
        now += 0.05;
        rt.frame(now);
        assert!(rt.state.auto_queue && !rt.state.queue.is_empty());
        rt.state.stop_runs();
        assert!(!rt.state.auto_queue);
    }

    #[test]
    fn focus_hint_lasts_three_seconds_after_an_idle_window_wakes() {
        let mut rt = test_runtime();
        // The window clock advances while a resting app has no reasons to poll.
        rt.poll = None;
        rt.frame(30.0);
        assert!(rt.clock() - rt.state.clock > 3.0);
        rt.key(KeyEvent { key: Key::Text("h".into()), mods: Mods::default() });
        rt.frame(0.0);
        assert!(rt.state.inspect);
        rt.poll = Some(poll);
        rt.frame(0.0);
        let hint = rt.state.toasts.iter().find(|t| t.message.starts_with("Click for settings"))
            .expect("the first poll after H must not discard the hint");
        let key = format!("toast-{}", hint.id);
        assert!(rt.find(&key).is_some());
        assert_eq!(rt.next_wake(), Some(std::time::Duration::from_secs(3)));
        rt.frame(2.99);
        assert!(rt.find(&key).is_some());
        rt.frame(0.02);
        assert!(rt.find(&key).is_none());
    }

    #[test]
    fn focus_watches_forever_without_replacing_the_create_draft_or_layout() {
        let mut rt = test_runtime();
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let first = rt.state.feed_results().find(|r| !r.animated).unwrap().id.clone();
        rt.update(|s, _| {
            s.single_view = false;
            s.panel_feed = true;
            s.panel_avoid_open = true;
            s.auto_queue = true;
            s.follow_latest = false;
            s.cache_image(first.clone(), cache.rgba(4, 4, vec![128; 64]));
            s.prompt_edit.replace_text("a harbour at night");
            s.negative_edit.replace_text("fog");
            s.run_phase = ActiveRunPhase::Running {
                prompt_id: "watch".into(), step: 3, max_steps: 12,
                node_id: None, started_at: 0.0,
            };
        });
        settle(&mut rt);
        tap(&mut rt, "compare-focus");
        assert!(rt.state.inspect && rt.state.follow_latest);
        for key in ["create-panel", "single-controls", "inspect-live-line", "sbs-controls", "filmstrip"] {
            assert!(rt.find(key).is_none(), "unexpected {key} in Focus");
        }
        assert!(rt.find(&format!("single-pic-{first}")).is_some());
        tap(&mut rt, "stage-generating");
        assert!(rt.find("create-panel").is_some());
        hit(&mut rt, Key::Text("/".into()));
        assert!(rt.state.prompt_edit.focused);
        for n in 1..=2 {
            let mut next = rt.state.take(&first).unwrap().clone();
            next.id = format!("watch-{n}");
            next.created += n;
            let id = next.id.clone();
            rt.update(move |s, _| s.push_new_result(next));
            settle(&mut rt);
            assert!(viewer::shown(&rt.state).img.is_some(), "keep the old image while loading");
            rt.update(|s, _| s.cache_image(id.clone(), cache.rgba(4, 4, vec![80; 64])));
            settle(&mut rt);
            assert!(rt.find(&format!("single-pic-{id}")).is_some());
            assert!(rt.state.prompt_edit.focused && rt.state.auto_queue);
            assert_eq!(rt.state.prompt_edit.text, "a harbour at night");
            assert_eq!(rt.state.negative_edit.text, "fog");
        }
        tap(&mut rt, "stage-generating");
        assert!(rt.state.inspect && !rt.state.inspect_panel);
        hit(&mut rt, Key::Escape);
        assert!(!rt.state.inspect && !rt.state.single_view && rt.state.panel_feed);
        assert!(rt.find("sbs-controls").is_some());
    }

    #[test]
    fn full_screen_follows_finished_pictures_while_generating_forever() {
        let mut rt = test_runtime();
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let pixel = |cache: &rune::ImageCache| cache.rgba(4, 4, vec![128; 64]);
        let first = rt.state.feed_results().find(|r| !r.animated).unwrap().id.clone();
        rt.state.cache_image(first.clone(), pixel(&cache));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let pick = first.clone();
        rt.update(move |s, _| {
            s.select_result(&pick);
            s.follow_latest = true;
        });
        // Generate forever: the next run is always going, with step frames of its own.
        let running = |rt: &mut Runtime<StudioApp>, id: &str| {
            rt.state.run_phase = ActiveRunPhase::Running {
                prompt_id: id.into(),
                step: 4,
                max_steps: 24,
                node_id: Some("5".into()),
                started_at: 0.0,
            };
            rt.state.live_preview_image = Some(cache.rgba(4, 4, vec![40; 64]));
        };
        rt.state.auto_queue = true;
        rt.state.live_preview = true;
        running(&mut rt, "next-1");
        rt.key(KeyEvent { key: Key::Text("f".into()), mods: Mods::default() });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let shown = |rt: &Runtime<StudioApp>| {
            let sh = crate::viewer::shown(&rt.state);
            (sh.live, sh.res.map(|r| r.id.clone()))
        };
        assert_eq!(shown(&rt), (false, Some(first.clone())), "the step frames took the view");
        assert!(rt.find(&format!("viewer-pic-{first}")).is_some());

        // Each picture that lands takes the view, with its details, as the next run starts.
        let mut landed = |rt: &mut Runtime<StudioApp>, n: usize| {
            let mut take = rt.state.results.first().unwrap().as_ref().clone();
            take.id = format!("forever-{n}");
            take.prompt_id = format!("next-{n}");
            take.animated = false;
            take.created += 1;
            let id = take.id.clone();
            rt.update(move |s, _| s.push_new_result(take));
            rt.state.cache_image(id.clone(), pixel(&cache));
            std::thread::sleep(std::time::Duration::from_millis(50));
            running(rt, &format!("next-{}", n + 1));
            for _ in 0..10 {
                rt.frame(1.0 / 60.0);
            }
            id
        };
        rt.update(|s, _| s.panel_details = true);
        for n in 1..=2 {
            let id = landed(&mut rt, n);
            assert_eq!(shown(&rt), (false, Some(id.clone())));
            assert!(rt.find(&format!("viewer-pic-{id}")).is_some(), "forever-{n} isn't on screen");
            assert!(rt.state.panel_details, "details tab shows the landed take");
            assert!(rt.find("fullscreen-info").is_some(), "forever-{n} has no details");
            assert!(rt.find("fullscreen-live-card").is_none(), "the run's card took the details");
        }

        // Stepping back to an older picture stops following, so a new one never takes it.
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.follow_latest);
        let held = rt.state.selected_result_id.clone();
        landed(&mut rt, 3);
        assert_eq!(rt.state.selected_result_id, held);
        assert_eq!(shown(&rt).1, held);

        // A single run still develops in place from its step frames.
        rt.state.auto_queue = false;
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.state.follow_latest = true;
        assert!(shown(&rt).0, "a single run lost its step frames");
    }

    #[test]
    fn single_view_follows_each_new_picture_and_keeps_the_prompt_bar() {
        let mut rt = test_runtime();
        let mut now = 0.01;
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        // Let the demo feed load, then switch to one picture from the toolbar.
        for _ in 0..20 {
            now += 0.05;
            rt.frame(now);
        }
        click(&mut rt, "create-view-single", &mut now);
        assert!(rt.state.single_view);
        assert!(rt.find("single-stage").is_some() && rt.find("single-artwork").is_some());
        assert!(rt.find("positive-prompt-field").is_some(), "the prompt bar stays");
        assert!(rt.find("generate-button").is_some());

        // A new picture takes the stage once it lands.
        click(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("A paper boat on a pond");
        click(&mut rt, "generate-button", &mut now);
        for _ in 0..200 {
            if rt.state.queue.is_empty() {
                break;
            }
            now += 0.05;
            rt.frame(now);
        }
        for _ in 0..10 {
            now += 0.05;
            rt.frame(now);
        }
        let newest = rt.state.feed_results().next().map(|r| (r.title.clone(), r.id.clone()));
        let (title, id) = newest.unwrap();
        assert_eq!(title, "A paper boat on a pond");
        // It is selected and followed; the stage swaps to it once its picture has loaded
        // and holds the last one until then.
        assert_eq!(rt.state.selected_result_id.as_deref(), Some(id.as_str()));
        assert!(rt.state.follow_latest);
        let shown = crate::viewer::shown(&rt.state);
        let held = shown.res.map(|r| r.id.as_str());
        // Unified readiness: the stage holds a ready earlier picture until
        // the newest is ready; when nothing is ready it shows the selected
        // take itself (the last-resort fallback in `shown`).
        let newest_ready = crate::viewer::take_ready(
            &rt.state,
            rt.state.results.iter().find(|r| r.id == id).unwrap(),
        );
        let any_ready = rt
            .state
            .feed_results()
            .any(|r| crate::viewer::take_ready(&rt.state, r));
        assert!(
            (newest_ready && held == Some(id.as_str()))
                || (!newest_ready && (held != Some(id.as_str()) || !any_ready)),
            "showing {held:?} newest_ready={newest_ready} any_ready={any_ready}"
        );

        // The view is remembered, and Shift-Cmd-G goes back to the feed.
        assert!(rt.state.settings_snapshot().single_view);
        rt.key(KeyEvent { key: Key::Command('g'), mods: Mods { cmd: true, shift: true, ..Default::default() } });
        now += 0.05;
        rt.frame(now);
        assert!(!rt.state.single_view);
        assert_eq!(rt.state.workspace_mode, WorkspaceMode::App, "the graph stays shut");
        assert!(rt.find("single-stage").is_none());
    }

    #[test]
    fn create_can_finish_with_an_upscale_in_the_same_run() {
        use comfy_core::finish::{Finish, finish_of};
        let mut rt = test_runtime();
        let mut now = 0.01;
        let click = |rt: &mut Runtime<StudioApp>, key: &str, now: &mut f64| {
            rt.frame(*now);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            *now += 0.1;
            rt.frame(*now);
        };
        rt.state.select_workflow("starter-anima");
        rt.frame(now);
        let wf = rt.state.active_workflow().unwrap().clone();
        assert_eq!(rt.state.finish_options(&wf), Finish::ALL, "the demo server has upscalers");
        assert_eq!(rt.state.finish_for(&wf), Finish::Off, "off until chosen");
        assert_eq!(rt.state.finish_upscaler(&wf).as_deref(), Some("RealESRGAN_x4plus_anime_6B.pth"));

        // One press: 4x. The workflow itself is untouched; the run carries the upscale.
        click(&mut rt, "chip-upscale", &mut now);
        assert_eq!(rt.state.finish_for(&wf), Finish::Upscale);
        click(&mut rt, "positive-prompt-field", &mut now);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
        rt.paste("1girl, rooftop garden at night");
        now += 0.1;
        rt.frame(now);
        let before = rt.state.active_workflow().unwrap().prompt.clone();
        click(&mut rt, "generate-button", &mut now);
        let job = rt.state.queue.last().expect("a run started");
        assert_eq!(finish_of(&job.prompt), Finish::Upscale);
        // H1: typing kept the text in the prompt field, so the workflow still held
        // its own prompt before Generate; submitting writes the typed text into it.
        assert_eq!(
            comfy_core::workflows::prompt_text(&before),
            "1girl, solo, observatory dome, starlight, brass telescope, cel shading, crisp lineart"
        );
        assert_eq!(
            comfy_core::workflows::prompt_text(&rt.state.active_workflow().unwrap().prompt),
            "1girl, rooftop garden at night"
        );
        for _ in 0..200 {
            if rt.state.queue.is_empty() {
                break;
            }
            now += 0.05;
            rt.frame(now);
        }
        let take = rt.state.feed_results().next().unwrap();
        assert_eq!(take.dimensions.map(|d| d.width), Some(4096));

        // It is kept per workflow and remembered; the next press refines, then off.
        assert_eq!(rt.state.settings_snapshot().finishes.get(&wf.id), Some(&Finish::Upscale));
        click(&mut rt, "chip-upscale", &mut now);
        assert_eq!(rt.state.finish_for(&wf), Finish::Refine);
        click(&mut rt, "chip-upscale", &mut now);
        assert_eq!(rt.state.finish_for(&wf), Finish::Off);
        click(&mut rt, "generate-button", &mut now);
        assert_eq!(finish_of(&rt.state.queue.last().unwrap().prompt), Finish::Off);

        // Other modes don't offer it.
        rt.state.action = comfy_core::types::ActionKind::Edit;
        rt.frame(now + 0.1);
        assert!(rt.find("chip-upscale").is_none());
    }

    fn frames(rt: &mut Runtime<StudioApp>, n: usize) {
        for _ in 0..n {
            rt.frame(1.0 / 60.0);
        }
    }

    /// One wheel turn down over `key` through the public input path, settled.
    fn wheel_down(rt: &mut Runtime<StudioApp>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.wheel(x, y, -600.0);
        frames(rt, 30);
    }

    #[test]
    fn server_page_scrolls_at_a_short_window() {
        let mut rt = test_runtime();
        rt.set_viewport((1280.0, 720.0), 1.0);
        rt.update(|s, _| scene_server(s));
        frames(&mut rt, 10);
        // The page is taller than a 720 pt window: the logs sit below the fold.
        assert_eq!(rt.scroll_at_bottom("server-scroll"), Some(false));
        let hero_before = rt.presented("server-hero").unwrap().0;
        let logs_before = rt.presented("server-refresh-logs").unwrap().0;
        assert!(logs_before[1] + logs_before[3] > 720.0, "logs inside the window already: {logs_before:?}");
        wheel_down(&mut rt, "server-hero");
        let hero_after = rt.presented("server-hero").unwrap().0;
        let logs_after = rt.presented("server-refresh-logs").unwrap().0;
        assert!(hero_after[1] < hero_before[1], "wheel did not move the page: {hero_before:?} -> {hero_after:?}");
        assert!(logs_after[1] + logs_after[3] <= 720.0, "logs still below the fold: {logs_after:?}");
    }

    #[test]
    fn server_page_that_fits_does_not_scroll() {
        let mut rt = test_runtime();
        rt.set_viewport((1440.0, 1400.0), 1.0);
        rt.update(|s, _| scene_server(s));
        frames(&mut rt, 10);
        assert_eq!(rt.scroll_at_bottom("server-scroll"), Some(true));
        let hero_before = rt.presented("server-hero").unwrap().0;
        wheel_down(&mut rt, "server-hero");
        let hero_after = rt.presented("server-hero").unwrap().0;
        assert_eq!(hero_after, hero_before, "a page that fits must not move");
    }

    #[test]
    fn full_pages_scroll_at_the_minimum_window() {
        let mut rt = test_runtime();
        rt.set_viewport((1280.0, 640.0), 1.0);
        let cases: [(&str, fn(&mut StudioApp, &mut Tx), &str, &str); 3] = [
            ("gallery", (|s: &mut StudioApp, _tx: &mut Tx| scene_gallery(s)) as fn(&mut StudioApp, &mut Tx), "gallery-scroll", "gallery-grid"),
            ("workflows", (|s: &mut StudioApp, _tx: &mut Tx| { s.appearance = AppearanceMode::Dark; s.page = Page::Workflows; }) as fn(&mut StudioApp, &mut Tx), "workflows-scroll", "workflows-scroll"),
            ("tune", (|s: &mut StudioApp, _tx: &mut Tx| scene_studio_tune(s)) as fn(&mut StudioApp, &mut Tx), "inspector-scroll", "tune-drawer"),
        ];
        for (label, setup, scroll_key, wheel_key) in cases {
            rt.update(setup);
            frames(&mut rt, 10);
            assert_eq!(rt.scroll_at_bottom(scroll_key), Some(false), "{label} fits a 640 pt window");
            for _ in 0..6 {
                if rt.scroll_at_bottom(scroll_key) == Some(true) {
                    break;
                }
                wheel_down(&mut rt, wheel_key);
            }
            assert_eq!(rt.scroll_at_bottom(scroll_key), Some(true), "{label} wheel never reaches the bottom");
        }
        // The Settings sheet stays inside a short window and scrolls there.
        rt.set_viewport((1280.0, 420.0), 1.0);
        rt.update(|s, _| {
            scene_server(s);
            s.settings_open = true;
        });
        frames(&mut rt, 10);
        let card = rt.presented("settings-sheet").unwrap().0;
        assert!(card[1] >= 0.0 && card[1] + card[3] <= 420.0, "settings card outside the window: {card:?}");
        assert_eq!(rt.scroll_at_bottom("settings-scroll"), Some(false));
        wheel_down(&mut rt, "settings-sheet");
        assert_eq!(rt.scroll_at_bottom("settings-scroll"), Some(true));
    }

    fn test_runtime() -> Runtime<StudioApp> {
        let mut rt = Runtime::new(
            StudioApp::init(),
            view,
            (1440.0, 900.0),
            Env::new(true, 2.0),
        );
        rt.on_key = Some(on_key);
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn studio_renders_and_switches_between_app_and_graph_modes() {
        let mut rt = test_runtime();
        assert!(rt.find("studio-app-mode").is_some());
        assert!(rt.find("generate-button").is_some());
        assert!(!rt.state.sidebar.is_open());
        assert!(rt.find("workflow-tabs-bar").is_none());

        // The workflow list lives in the drawer now.
        rt.key(KeyEvent {
            key: Key::Command('b'),
            mods: Mods {
                cmd: true,
                ..Default::default()
            },
        });
        rt.frame(0.02);
        assert!(rt.find("workflow-tabs-bar").is_some());
        rt.key(KeyEvent {
            key: Key::Command('b'),
            mods: Mods {
                cmd: true,
                ..Default::default()
            },
        });
        rt.frame(0.02);

        // Press Cmd+G to toggle into the interactive Node Graph mode
        rt.key(KeyEvent {
            key: Key::Command('g'),
            mods: Mods {
                cmd: true,
                ..Default::default()
            },
        });
        rt.frame(0.05);
        assert_eq!(rt.state.workspace_mode, WorkspaceMode::Graph);
        assert!(rt.find("node-graph-page").is_some());
        assert!(rt.find("graph-node-5").is_some());
    }

    #[test]
    fn simulated_run_queues_and_advances_steps() {
        let mut rt = test_runtime();
        let (gx, gy) = rt.find("generate-button").unwrap();
        rt.pointer_move(gx, gy);
        rt.pointer_down(gx, gy);
        rt.pointer_up(gx, gy);
        rt.frame(0.02);
        assert!(matches!(rt.state.run_phase, ActiveRunPhase::Running { .. }));
        assert_eq!(rt.state.queue.len(), 1);
    }

    #[test]
    fn sidebar_drawer_closes_on_escape_a_scrim_press_and_a_workflow_pick() {
        let mut rt = test_runtime();
        let toggle = || KeyEvent {
            key: Key::Command('b'),
            mods: Mods {
                cmd: true,
                ..Default::default()
            },
        };

        rt.key(toggle());
        rt.frame(0.02);
        assert!(rt.find("sidebar").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.02);
        assert!(rt.find("sidebar").is_none());

        rt.key(toggle());
        rt.frame(0.02);
        let (sx, sy) = rt.find("sidebar-scrim").unwrap();
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(0.02);
        assert!(rt.find("sidebar").is_none());

        rt.key(toggle());
        rt.frame(0.02);
        // Pick a workflow that is not already active, so a scrim press cannot pass this.
        let active = rt.state.active_workflow().map(|w| w.id.clone());
        let id = rt
            .state
            .workflows
            .iter()
            .map(|w| w.id.clone())
            .find(|id| Some(id) != active.as_ref())
            .unwrap();
        let (wx, wy) = rt.find(&format!("sb-wf-{id}")).unwrap();
        rt.pointer_move(wx, wy);
        rt.pointer_down(wx, wy);
        rt.pointer_up(wx, wy);
        rt.frame(0.02);
        assert_eq!(rt.state.active_workflow().map(|w| w.id.clone()), Some(id));
        assert!(!rt.state.sidebar.is_open());
        assert!(rt.find("sidebar").is_none());
    }

    /// The title strip's status says "Demo" quietly in the demo workspace, nothing while
    /// a real server is idle, and words for anything to act on.
    #[test]
    fn title_strip_status_speaks_only_when_there_is_something_to_say() {
        let mut rt = test_runtime();
        let says = |rt: &Runtime<StudioApp>, words: &str| {
            rt.elements().iter().any(|e| e.text.as_deref() == Some(words))
        };
        let settle = |rt: &mut Runtime<StudioApp>| {
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        };
        assert!(says(&rt, "Demo"), "the demo workspace is named");

        // A real server, idle: one square glyph button and no words.
        rt.update(|s, _| {
            s.client = None;
            s.demo_mode = false;
            s.last_demo_mode = false;
            s.connection = comfy_core::types::ConnectionState::Connected;
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
        });
        settle(&mut rt);
        assert!(!says(&rt, "Demo") && !says(&rt, "Offline"));
        let chip = rt.presented("activity-capsule").expect("status stays reachable").0;
        assert!(chip[2] <= 30.0, "idle is one icon button: {chip:?}");

        // Mid-run: the step count.
        rt.update(|s, _| {
            s.run_phase = ActiveRunPhase::Running {
                prompt_id: "t".into(),
                step: 16,
                max_steps: 24,
                node_id: None,
                started_at: 0.0,
            }
        });
        settle(&mut rt);
        assert!(says(&rt, "16 / 24"));

        // Offline: the word, and Connect one press away.
        rt.update(|s, _| {
            s.run_phase = ActiveRunPhase::Idle;
            s.connection = comfy_core::types::ConnectionState::Disconnected;
        });
        settle(&mut rt);
        assert!(says(&rt, "Offline") && says(&rt, "Connect"));

        // Tight: Create and Graph never touch the Compare and Single switch.
        rt.set_viewport((920.0, 640.0), 1.0);
        settle(&mut rt);
        let graph = rt.presented("segment-Graph").expect("Graph tab").0;
        let views = rt.presented("create-view-switch").expect("view switch").0;
        assert!(graph[0] + graph[2] + 8.0 <= views[0], "{graph:?} {views:?}");
    }

    #[test]
    fn title_strip_clears_windows_caption_buttons_and_view_controls() {
        // Render the strip at full window width, even on a Mac with a sidebar.
        let mut rt = Runtime::new(
            StudioApp::init(),
            |s, cx| {
                build_topbar(s, &StudioTheme::build(true), cx.chrome_insets(), false, &mut vec![])
            },
            (920.0, 640.0),
            Env::new(true, 1.0),
        );
        let check = |rt: &mut Runtime<StudioApp>, state: &str| {
            for (scale, inset) in [(1.0, 138.0), (1.44, 137.5)] {
                let mut chrome = rune::ChromeInsets::default();
                chrome.trailing = inset;
                rt.set_chrome_insets(chrome);
                for width in [
                    920., 1063., 1064., 1074., 1100., 1179., 1180., 1190., 1200., 1220., 1240.,
                    1300., 1440.,
                ] {
                    rt.set_viewport((width, 1390.0), scale);
                    frames(rt, 3);
                    let project = rt.presented("project-pill").unwrap().0;
                    let tabs = rt.presented("workspace-mode-switch").unwrap().0;
                    let views = rt.presented("create-view-switch").unwrap().0;
                    let status = rt.presented("queue-popover-trigger").unwrap().0;
                    let gap = views[0] - (tabs[0] + tabs[2]);
                    assert!(
                        project[0] + project[2] + 8.0 <= tabs[0],
                        "{state} at {width} @{scale}: {project:?} {tabs:?}"
                    );
                    assert!(gap >= 8.0, "{state} at {width} @{scale}: gap {gap}");
                    assert!(status[0] + status[2] <= width - inset - 5.0, "{state}: {status:?}");
                    if state == "idle" && width == 1220.0 {
                        assert!((tabs[0] + tabs[2] / 2.0 - width / 2.0).abs() < 1.0);
                        for label in ["Compare", "Single"] {
                            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(label)));
                        }
                    }
                }
            }
        };

        rt.update(|s, _| {
            topbar_server_state(s, "qa-topbar-offline");
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Idle;
        });
        assert_eq!(rt.state.connect_verb(), "Connect");
        check(&mut rt, "Connect");
        rt.update(|s, _| {
            s.profile_ssh_edit.replace_text("test-host");
            s.profile_service_edit.replace_text("test-service");
            s.projects[0].name = "A project name long enough to truncate".into();
        });
        assert_eq!(rt.state.connect_verb(), "Start ComfyUI");
        check(&mut rt, "Start ComfyUI");
        rt.update(|s, _| topbar_server_state(s, "qa-topbar-connected"));
        check(&mut rt, "idle");
        rt.update(|s, _| scene_topbar_running(s));
        check(&mut rt, "running");
        rt.update(|s, _| {
            s.queue.clear();
            s.run_phase = ActiveRunPhase::Failed { message: "Failed".into() };
        });
        check(&mut rt, "failed");
    }

    #[test]
    fn quiet_activity_capsule_still_opens_the_queue_popover() {
        let mut rt = test_runtime();
        let (cx, cy) = rt.find("activity-capsule").unwrap();
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.02);
        assert!(rt.state.queue_popover_open);
        assert!(rt.find("queue-popover-content").is_some());
    }

    #[test]
    fn navigation_shortcuts_reach_gallery_manager_and_server() {
        let mut rt = test_runtime();
        for (ch, expected_key) in [
            ('2', "gallery-page"),
            ('3', "workflows-page"),
            ('4', "manager-page"),
            ('5', "server-page"),
        ] {
            rt.key(KeyEvent {
                key: Key::Command(ch),
                mods: Mods {
                    cmd: true,
                    ..Default::default()
                },
            });
            rt.frame(0.02);
            assert!(rt.find(expected_key).is_some(), "missing {expected_key}");
        }
    }

    #[test]
    fn fullscreen_viewer_follows_new_results_and_steps_with_arrows() {
        let mut rt = test_runtime();
        assert!(!rt.state.viewer_fullscreen);
        assert!(rt.find("fullscreen-viewer").is_none());

        // Open full screen viewer with F
        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(rt.state.viewer_fullscreen);
        assert!(rt.find("fullscreen-viewer").is_some());
        assert!(rt.find("fullscreen-controls").is_some());
        assert!(rt.find("fullscreen-new-image").is_none());

        // Push a new result while full screen is open and follow_latest is on
        let mut new_res = rt.state.results.first().unwrap().as_ref().clone();
        new_res.id = "test-new-1".into();
        new_res.prompt_id = "run-new-1".into();
        new_res.title = "Fresh observatory render".into();
        rt.state.push_new_result(new_res);
        rt.frame(0.05);

        assert_eq!(rt.state.selected_result_id.as_deref(), Some("test-new-1"));
        assert!(rt.find("fullscreen-viewer").is_some());

        // Step right to an older result: follow_latest turns off and "New image" pill appears
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(!rt.state.follow_latest);
        assert_ne!(rt.state.selected_result_id.as_deref(), Some("test-new-1"));
        assert!(rt.find("fullscreen-new-image").is_some());

        // Step left back to the newest result: follow_latest turns back on
        rt.key(KeyEvent {
            key: Key::Left,
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(rt.state.follow_latest);
        assert_eq!(rt.state.selected_result_id.as_deref(), Some("test-new-1"));
        assert!(rt.find("fullscreen-new-image").is_none());

        // Close with Esc
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(!rt.state.viewer_fullscreen);
        assert!(rt.find("fullscreen-viewer").is_none());
    }

    #[test]
    fn fullscreen_keeps_the_last_picture_up_and_takes_a_prompt() {
        let mut rt = test_runtime();
        // A Create take: the panel follows the take on screen, and its workflow has a prompt.
        let id = rt
            .state
            .feed_results()
            .find(|r| !r.animated && r.action == comfy_core::types::ActionKind::Create)
            .unwrap()
            .id
            .clone();
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        rt.state.cache_image(id.clone(), cache.rgba(4, 4, vec![128; 64]));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let pick = id.clone();
        rt.update(move |s, _| {
            s.select_result(&pick);
            s.follow_latest = true;
        });
        let press = |rt: &mut Runtime<StudioApp>, k: Key| {
            rt.key(KeyEvent {
                key: k,
                mods: Mods::default(),
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
        };
        press(&mut rt, Key::Text("f".into()));
        assert!(rt.find(&format!("viewer-pic-{id}")).is_some());

        // A new take lands before its picture has loaded: the last one stays up.
        let mut fresh = rt.state.results.first().unwrap().as_ref().clone();
        fresh.id = "fresh-take".into();
        fresh.prompt_id = "fresh-run".into();
        fresh.animated = false;
        rt.update(move |s, _| s.push_new_result(fresh));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.selected_result_id.as_deref(), Some("fresh-take"));
        assert!(rt.find("fullscreen-artwork").is_some());
        assert!(rt.find("viewer-pic-fresh-take").is_none());

        // Once it loads, it takes the old one's place.
        let img = cache.rgba(4, 4, vec![200; 64]);
        std::thread::sleep(std::time::Duration::from_millis(100));
        rt.update(move |s, _| s.cache_image("fresh-take".into(), img));
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("viewer-pic-fresh-take").is_some());

        // P turns step previews off and on.
        let was = rt.state.live_preview;
        press(&mut rt, Key::Text("p".into()));
        assert_eq!(rt.state.live_preview, !was);
        press(&mut rt, Key::Text("p".into()));
        assert_eq!(rt.state.live_preview, was);

        // Slash brings the prompt panel up beside the picture; the page keeps an empty slot.
        rt.update(|s, _| s.panel_viewer = false);
        rt.frame(1.0 / 60.0);
        press(&mut rt, Key::Text("/".into()));
        assert!(rt.state.panel_viewer && !rt.state.panel_details);
        assert!(rt.find("prompt-composer").is_some());
        assert!(rt.find("prompt-composer-lent").is_some());
        assert!(rt.find("fullscreen-viewer").is_some());

        // Escape blurs the prompt, then closes its bar, then closes the viewer.
        assert!(
            rt.state.prompt_edit.focused,
            "the caret goes into the prompt"
        );
        // Typing an F in the prompt doesn't close the viewer.
        press(&mut rt, Key::Text("f".into()));
        assert!(rt.state.viewer_fullscreen);
        press(&mut rt, Key::Escape);
        assert!(!rt.state.prompt_edit.focused);
        assert!(rt.state.panel_viewer && rt.state.viewer_fullscreen);
        press(&mut rt, Key::Escape);
        assert!(!rt.state.viewer_fullscreen, "Esc closes the viewer, not the panel");
        assert!(rt.find("prompt-composer").is_some());
        assert!(rt.find("prompt-composer-lent").is_none());
    }

    #[test]
    fn viewer_tune_keeps_generate_clear_and_escape_returns_to_the_prompt() {
        let mut rt = test_runtime();
        rt.update(|s, _| s.tags.clear());
        let press = |rt: &mut Runtime<StudioApp>, key, mods| {
            rt.key(KeyEvent { key, mods });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
        };
        press(&mut rt, Key::Text("f".into()), Mods::default());
        // The panel opens with the viewer; / keeps it on Make with the caret in
        // the prompt. It never toggles closed and never shows the old pill.
        press(&mut rt, Key::Text("/".into()), Mods::default());
        assert!(rt.state.panel_viewer && !rt.state.panel_details);
        assert!(rt.state.prompt_edit.focused);
        assert!(rt.find("create-panel").is_some());
        press(&mut rt, Key::Text("/".into()), Mods::default());
        assert!(rt.state.panel_viewer && !rt.state.panel_details);
        assert!(rt.find("create-panel").is_some());
        // Ctrl+E opens All controls inside the panel; Generate stays clear of it.
        press(
            &mut rt,
            Key::Command('e'),
            Mods {
                cmd: true,
                ..Default::default()
            },
        );
        assert!(rt.state.panel_controls_open);
        let generate = rt.presented("generate-button").unwrap().0;
        let panel = rt.presented("create-panel").unwrap().0;
        assert!(generate[0] + generate[2] <= panel[0] + panel[2] && generate[0] >= panel[0]);
        assert!(rt.find("fullscreen-info").is_none());

        assert!(rt.find("controls-filter").is_some());
        rt.update(|s, _| s.controls_filter.focused = true);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.controls_filter.focused);
        press(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.controls_filter.focused);
        assert!(rt.state.panel_controls_open && rt.state.viewer_fullscreen);
        press(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.viewer_fullscreen, "Esc closes the viewer after the field");

        rt.set_viewport((920.0, 640.0), 1.0);
        rt.update(|s, _| scene_studio_live(s));
        press(&mut rt, Key::Text("f".into()), Mods::default());
        let live = rt.presented("fullscreen-live-step").unwrap().0;
        let panel = rt.presented("create-panel").unwrap().0;
        assert!(live[0] + live[2] <= panel[0], "{live:?} overlaps panel {panel:?}");
        assert!(rt.find("fullscreen-preview-toggle").is_none());
        assert!(rt.find("panel-previews").is_some());
    }

    #[test]
    fn panel_keys_toggle_with_the_prompt_focused_and_i_opens_details() {
        let mut rt = test_runtime();
        let press = |rt: &mut Runtime<StudioApp>, key, mods| {
            rt.key(KeyEvent { key, mods });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
        };
        rt.update(|s, _| {
            s.single_view = true;
            s.panel_single = true;
            s.focus_composer = true;
            s.tags.clear();
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.prompt_edit.focused);
        // Mod+. with the prompt focused closes, then reopens with the caret back.
        press(
            &mut rt,
            Key::Command('.'),
            Mods {
                cmd: true,
                ..Default::default()
            },
        );
        assert!(!rt.state.panel_single, "mod+. closes with the prompt focused");
        press(
            &mut rt,
            Key::Command('.'),
            Mods {
                cmd: true,
                ..Default::default()
            },
        );
        assert!(rt.state.panel_single && rt.state.prompt_edit.focused);
        // In the viewer, I opens the docked panel on Details when it is
        // closed, and toggles back to Make when it is open there.
        press(&mut rt, Key::Escape, Mods::default());
        press(&mut rt, Key::Text("f".into()), Mods::default());
        assert!(rt.state.viewer_fullscreen);
        rt.update(|s, _| s.panel_viewer = false);
        press(&mut rt, Key::Text("i".into()), Mods::default());
        assert!(rt.state.panel_viewer && rt.state.panel_details);
        press(&mut rt, Key::Text("i".into()), Mods::default());
        assert!(rt.state.panel_viewer && !rt.state.panel_details);
    }

    #[test]
    fn double_click_in_single_opens_the_viewer() {
        let mut rt = test_runtime();
        rt.update(|s, _| s.single_view = true);
        rt.frame(1.0 / 60.0);
        let (x, y) = rt.find("single-artwork").unwrap();
        for _ in 0..2 {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.viewer_fullscreen, "double-click opens the viewer");
    }

    #[test]
    fn create_compares_workflows_side_by_side_and_keeps_the_switcher_inside_the_bar() {
        let mut rt = test_runtime();
        rt.set_viewport((920.0, 640.0), 1.0);
        rt.update(|s, _| scene_create_compare(s));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        // One column per workflow for this prompt, the live run in its own.
        for i in 0..4 {
            assert!(rt.find(&format!("sbs-cell-{i}")).is_some(), "column {i}");
        }
        assert!(rt.find("sbs-live").is_some());
        assert!(rt.find("filmstrip").is_none(), "a short page gives the strip's height to the picture");
        // Create mounts no gallery grid.
        assert!(rt.find("gallery-grid").is_none());
        let bar = rt.presented("prompt-composer").unwrap().0;
        let chooser = rt.presented("chip-workflow").expect("workflow chip").0;
        assert!(chooser[0] + chooser[2] <= bar[0] + bar[2], "workflow chip outside the bar: {chooser:?} in {bar:?}");
        // A press on a column's name switches to that workflow, keeping the subject.
        let before = rt.state.active_workflow_id.clone();
        let (x, y) = rt.find("sbs-use-0").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.state.active_workflow_id, before);
        assert!(rt.state.prompt_edit.text.contains("observatory dome"));
    }

    /// Frames until the compare stage settles, then each cell's picture rect.
    fn compare_rects(rt: &mut Runtime<StudioApp>) -> Vec<[f32; 4]> {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        (0..4)
            .filter_map(|i| {
                rt.presented(&format!("sbs-take-{i}"))
                    .or_else(|| rt.presented(&format!("sbs-empty-{i}")))
                    .map(|r| r.0.map(f32::round))
            })
            .collect()
    }

    fn compare_rows(rt: &Runtime<StudioApp>) -> usize {
        (0..4).filter(|r| rt.find(&format!("sbs-row-{r}")).is_some()).count()
    }

    #[test]
    fn the_saved_compare_profile_shows_four_takes_two_by_two_and_large() {
        let mut rt = test_runtime();
        rt.set_viewport((1220.0, 1390.0), 1.44);
        rt.update(|s, _| scene_compare_four(s));
        let rects = compare_rects(&mut rt);
        assert_eq!(rects.len(), 4, "four cells: {rects:?}");
        assert_eq!(compare_rows(&rt), 2, "two rows");
        // The portraits are large, not the 360 px strip of the report.
        assert!(rects[0][3] >= 480.0, "first portrait too small: {:?}", rects[0]);
        // The empty slot is narrower than the pictures.
        assert!(rects[1][2] < rects[0][2], "slot {:?} vs take {:?}", rects[1], rects[0]);
        // Everything sits on the stage left of the panel and above the take bar.
        let panel = rt.presented("create-panel").unwrap().0;
        let bar = rt.presented("create-take-bar").unwrap().0;
        for (i, r) in rects.iter().enumerate() {
            assert!(r[0] + r[2] <= panel[0] + 0.5, "cell {i} under the panel: {r:?}");
            assert!(r[1] + r[3] <= bar[1] + 0.5, "cell {i} under the take bar: {r:?}");
        }
        for i in 0..4 {
            let name = rt.presented(&format!("sbs-use-{i}")).unwrap().0;
            let art = rects[i];
            assert!(name[1] >= art[1] + art[3] - 0.5, "caption {i} above its picture");
            assert!(name[1] - (art[1] + art[3]) <= 16.0, "caption {i} drifts from its picture");
            assert!(name[3] >= 24.0, "name {i} is too small to press: {name:?}");
        }
        // The profile the user saved is left as it was.
        let s = &rt.state;
        assert!(!s.single_view && s.panel_feed && s.panel_single && s.panel_controls_open);

        // A press on a picture selects it; a press on a name switches workflow.
        let (x, y) = rt.find("sbs-take-2").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.selected_result_id.as_deref(), Some("demo|mix-01|9|/mix-01.png"));
        let before = rt.state.active_workflow_id.clone();
        let (x, y) = rt.find("sbs-use-0").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.state.active_workflow_id, before);
        assert!(rt.state.prompt_edit.text.contains("sundress"), "the prompt stays");
    }

    #[test]
    fn compare_layout_settles_after_each_resize() {
        let mut rt = test_runtime();
        rt.set_viewport((1220.0, 1390.0), 1.44);
        rt.update(|s, _| scene_compare_four(s));
        let mut seen = Vec::new();
        for (size, scale) in [
            ((1220.0, 1390.0), 1.44),
            ((1440.0, 900.0), 1.0),
            ((920.0, 640.0), 1.0),
            ((1600.0, 700.0), 1.0),
            ((1220.0, 1390.0), 1.44),
        ] {
            rt.set_viewport(size, scale);
            let first = compare_rects(&mut rt);
            let again = compare_rects(&mut rt);
            assert_eq!(first, again, "layout still moving at {size:?}");
            assert_eq!(first.len(), 4, "cells at {size:?}");
            let stage = rt.presented("create-sbs").unwrap().0;
            for r in &first {
                assert!(r[0] >= stage[0] - 0.5 && r[0] + r[2] <= stage[0] + stage[2] + 0.5, "{r:?} outside {stage:?} at {size:?}");
                assert!(r[1] >= stage[1] - 0.5 && r[1] + r[3] <= stage[1] + stage[3] + 0.5, "{r:?} outside {stage:?} at {size:?}");
                assert!(r[3] >= 72.0, "picture too small at {size:?}: {r:?}");
            }
            seen.push((compare_rows(&rt), first));
        }
        // Back at the first size, the same layout as at the start.
        assert_eq!(seen.first(), seen.last());
    }

    #[test]
    fn compare_controls_name_the_views_and_reach_one_large_picture() {
        let mut rt = test_runtime();
        rt.set_viewport((1440.0, 900.0), 1.0);
        rt.update(|s, _| scene_compare_four(s));
        compare_rects(&mut rt);
        let toggle = rt.presented("panel-toggle").unwrap().0;
        assert!(toggle[2] >= 80.0, "the panel toggle is labelled when there is room: {toggle:?}");
        let (x, y) = rt.find("panel-toggle").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        compare_rects(&mut rt);
        assert!(!rt.state.panel_feed, "the toggle hides the panel");
        assert!(rt.find("create-panel").is_none());
        assert!(rt.find("positive-prompt-field").is_some(), "the compact composer takes over");
        rt.update(|s, _| s.panel_feed = true);

        // Compare and Single are one labelled switch, in the title strip only.
        let views = |rt: &Runtime<StudioApp>| {
            ["create-view-feed", "create-view-single"].map(|k| key_count(rt, k))
        };
        let labels = |rt: &Runtime<StudioApp>| {
            rt.elements()
                .iter()
                .filter(|e| e.text.as_deref().is_some_and(|t| t == "Compare" || t == "Single"))
                .count()
        };
        compare_rects(&mut rt);
        assert_eq!(views(&rt), [1, 1]);
        assert_eq!(labels(&rt), 2, "each view named once");
        let bar = rt.presented("topbar").unwrap().0;
        let single = rt.presented("create-view-single").unwrap().0;
        assert!(single[1] + single[3] <= bar[1] + bar[3] + 0.5, "the switch is in the title strip");

        // Tight: icons with tooltips, and Single is still one press away.
        rt.set_viewport((920.0, 640.0), 1.0);
        compare_rects(&mut rt);
        assert_eq!(labels(&rt), 0, "icons only when tight");
        assert!(rt.find("panel-toggle").is_some(), "the panel stays one press away");
        let (x, y) = rt.find("create-view-single").expect("the Single icon in a tight window");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.single_view);
        assert!(rt.find("single-artwork").is_some());
        // The same switch leads back, and the panel button is still there in Single.
        assert!(rt.find("panel-toggle").is_some(), "Hide panel in Single");
        let (x, y) = rt.find("create-view-feed").expect("Compare from Single");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        compare_rects(&mut rt);
        assert!(!rt.state.single_view);
    }

    #[test]
    fn minimum_window_keeps_picture_and_run_controls_inside() {
        let mut rt = test_runtime();
        rt.set_viewport((920.0, 640.0), 1.0);
        rt.update(|s, _| {
            scene_studio_live(s);
            s.single_view = true;
            s.auto_queue = true;
            s.mac_sidebar_hidden = false;
            s.panel_single = true;
            s.panel_details = false;
            s.prompt_edit.replace_text("changed for the next run");
            s.quality = comfy_core::models::Quality::Draft;
            s.batch_runs = 4;
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let panel = rt.presented("create-panel").unwrap().0;
        let expect_w = if cfg!(target_os = "macos") { 300.0 } else { 320.0 };
        assert_eq!(panel[2], expect_w, "panel width at minimum: {panel:?}");
        let art = rt.presented("single-artwork").unwrap().0;
        assert!(art[2] >= 370.0, "picture narrower than 370: {art:?}");
        let stop = rt.presented("panel-stop").unwrap().0;
        assert!(
            stop[0] >= panel[0] && stop[0] + stop[2] <= panel[0] + panel[2],
            "Stop outside the panel: {stop:?} in {panel:?}"
        );
        let prev = rt.presented("panel-previews").unwrap().0;
        assert!(prev[0] + prev[2] <= 920.0, "previews outside the window: {prev:?}");
        let next = rt.presented("panel-next").unwrap().0;
        assert!(
            next[0] + next[2] <= panel[0] + panel[2],
            "diff badges overflow the panel: {next:?} in {panel:?}"
        );
    }

    #[test]
    fn compare_use_returns_to_the_viewer_prompt() {
        let mut rt = test_runtime();
        rt.update(|s, _| {
            scene_tray(s, &["run-04", "run-05"]);
            s.viewer_fullscreen = true;
            compare::open(s);
        });
        rt.frame(0.5);
        let id = rt.state.tray()[0].clone();
        let prompt = comfy_core::workflows::prompt_text(&rt.state.take(&id).unwrap().prompt);
        assert!(!prompt.is_empty());
        let (x, y) = rt.find("compare-use-A").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.6);
        assert!(rt.state.compare_view.is_none());
        assert!(rt.state.viewer_fullscreen);
        assert!(rt.state.panel_viewer && !rt.state.panel_details);
        assert_eq!(rt.state.prompt_edit.text, prompt);
    }

    #[test]
    fn the_picture_flies_from_its_tile_into_the_viewer() {
        let mut rt = test_runtime();
        // The tile lives on the side by side stage.
        rt.update(|s, _| s.single_view = false);
        let id = rt
            .state
            .feed_results()
            .find(|r| !r.animated)
            .unwrap()
            .id
            .clone();
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let img = cache.rgba(4, 4, vec![128; 64]);
        rt.state.cache_image(id.clone(), img);
        std::thread::sleep(std::time::Duration::from_millis(100));
        rt.update(move |s, _| s.select_result(&id));
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let tile = rt.presented("stage-artwork").expect("tile").0;
        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 120.0);
        let first = rt.presented("fullscreen-artwork").expect("viewer art").0;
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
        }
        let settled = rt.presented("fullscreen-artwork").unwrap().0;
        // It starts where the tile was, not at its final size, and lands in the viewer.
        assert!(
            first[2] < settled[2] * 0.7 && (first[0] - tile[0]).abs() < 80.0,
            "no flight: tile {tile:?} first {first:?} settled {settled:?}"
        );

        // Closing flies it home to its tile.
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 120.0);
        let leaving = rt.presented("stage-artwork").expect("tile again").0;
        assert!(leaving[2] > tile[2] * 1.3, "no flight home: {leaving:?} vs {tile:?}");
    }

    #[test]
    fn fullscreen_delete_confirm_renders_above_viewer_and_esc_closes_confirm_first() {
        let mut rt = test_runtime();
        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(rt.state.viewer_fullscreen);
        rt.key(KeyEvent {
            key: Key::Text("i".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        let (dx, dy) = rt.find("fullscreen-delete").unwrap();
        rt.pointer_move(dx, dy);
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(0.05);
        assert!(rt.state.delete_confirm_id.is_some());
        assert!(rt.find("delete-confirm").is_some());
        assert!(rt.find("confirm-delete-btn").is_some());

        // First Esc closes the confirmation dialog while keeping fullscreen open.
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(rt.state.delete_confirm_id.is_none());
        assert!(rt.state.viewer_fullscreen);

        // Second Esc closes fullscreen.
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(!rt.state.viewer_fullscreen);
    }

    #[test]
    fn delete_confirmation_stays_pressable_over_the_modal_viewer() {
        let mut rt = test_runtime();
        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        rt.key(KeyEvent {
            key: Key::Text("i".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        let before = rt.state.results.len();
        for key in ["fullscreen-delete", "confirm-delete-btn"] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.05);
        }
        assert_eq!(rt.state.results.len(), before - 1);
    }
    fn workflows_runtime(size: (f32, f32), scene: fn(&mut StudioApp)) -> Runtime<StudioApp> {
        let mut rt = test_runtime();
        rt.set_viewport(size, 1.0);
        rt.update(|s, _| scene(s));
        frames(&mut rt, 10);
        rt
    }

    fn press(rt: &mut Runtime<StudioApp>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frames(rt, 3);
    }

    #[test]
    fn workflows_page_leads_with_the_library_across_the_width() {
        let rt = workflows_runtime((1220.0, 1390.0), scene_workflows_library);
        let own = rt.presented("wf-own-grid").expect("own grid").0;
        let built_in = rt.presented("wf-built-in").expect("built-in section").0;
        assert!(own[1] < built_in[1], "the library comes before the built-in ones");
        let rows: Vec<f32> = ["scene-wf-eros", "starter-anima", "scene-wf-krea", "scene-wf-recipe"]
            .iter()
            .map(|id| rt.presented(&format!("wf-card-{id}")).unwrap_or_else(|| panic!("card {id}")).0[1])
            .collect();
        assert!(rows[..3].iter().all(|y| *y == rows[0]), "the library fills the width: {rows:?}");
        for id in ["scene-wf-eros", "scene-wf-krea", "scene-wf-inks"] {
            let card = rt.presented(&format!("wf-card-{id}")).unwrap().0;
            let last = rt.presented(&format!("wf-ren-{id}")).unwrap().0;
            assert!(last[0] + last[2] <= card[0] + card[2], "{id} tools overflow: {last:?} {card:?}");
        }
        // Pinned ones lead in pin order, and the active one says so.
        let order: Vec<_> = workflows_page::own_workflows(&rt.state, "").iter().map(|w| w.id.clone()).collect();
        assert_eq!(&order[..2], ["scene-wf-eros", "starter-anima"]);
        assert_eq!(order.len(), 6);
        assert!(rt.find("wf-active-scene-wf-eros").is_some());
        for key in ["wf-graph-scene-wf-krea", "wf-dup-scene-wf-krea", "wf-ren-scene-wf-krea", "wf-uses-scene-wf-krea"] {
            assert!(rt.find(key).is_some(), "{key}");
        }
    }

    #[test]
    fn workflows_page_cards_stay_inside_small_windows() {
        for size in [(920.0, 640.0), (1440.0, 900.0)] {
            let rt = workflows_runtime(size, scene_workflows_library);
            let card = rt.presented("wf-card-scene-wf-eros").expect("card").0;
            assert!(card[0] + card[2] <= size.0, "{size:?}: {card:?}");
            let search = rt.presented("workflows-search").expect("search").0;
            assert!(search[0] + search[2] <= size.0, "{size:?}: {search:?}");
        }
    }

    #[test]
    fn workflows_page_use_switches_through_pick_workflow() {
        let mut rt = workflows_runtime((1440.0, 900.0), scene_workflows_library);
        press(&mut rt, "wf-use-scene-wf-recipe");
        assert_eq!(rt.state.active_workflow_id, "scene-wf-recipe");
        assert_eq!(rt.state.page, Page::Studio);
        rt.update(|s, _| s.page = Page::Workflows);
        frames(&mut rt, 5);
        press(&mut rt, "wf-row-starter-anima");
        assert_eq!(rt.state.active_workflow_id, "starter-anima");
        assert_eq!(rt.state.page, Page::Studio);
    }

    #[test]
    fn workflow_cards_load_the_destination_style_with_or_without_the_current_subject() {
        for keep in [true, false] {
            let mut rt = workflows_runtime((1440.0, 900.0), scene_workflows_library);
            rt.update(|s, _| {
                s.prompt_edit.replace_text("masterpiece, a lighthouse at dusk");
                s.negative_edit.replace_text("source only");
                s.sync_prompt_edits_to_workflow();
                // Even an untouched saved subject can be carried explicitly.
                s.prompt_templates.remove(&s.active_workflow_id);
            });
            settle(&mut rt);
            if !keep {
                tap(&mut rt, "wf-keep-subject");
            }
            let id = "starter-anima";
            let own = rt.state.prompt_template(id).unwrap();
            let head = rt.state.effective_head(id);
            let target = rt.state.workflows.iter().find(|w| w.id == id).unwrap();
            let loras = rt.state.workflow_loras(target);
            assert!(!loras.is_empty());
            tap(&mut rt, "wf-row-starter-anima");
            assert_eq!(rt.state.page, Page::Studio);
            assert_eq!(rt.state.active_workflow_id, id);
            assert_eq!(rt.state.workflow_loras(rt.state.active_workflow().unwrap()), loras);
            assert_eq!(rt.state.negative_edit.text, own.negative);
            let expected = if keep {
                comfy_core::prompt_head::join_head(&head, "a lighthouse at dusk")
            } else {
                own.positive
            };
            assert_eq!(rt.state.prompt_edit.text, expected);
        }
    }

    #[test]
    fn workflows_page_pins_and_actions() {
        let mut rt = workflows_runtime((1440.0, 900.0), scene_workflows_library);
        press(&mut rt, "wf-pin-scene-wf-krea");
        assert!(rt.state.quick_pins.iter().any(|p| p == "scene-wf-krea"));
        assert_eq!(rt.state.page, Page::Workflows, "pinning does not leave the page");
        press(&mut rt, "wf-pin-scene-wf-krea");
        assert!(!rt.state.quick_pins.iter().any(|p| p == "scene-wf-krea"));
        press(&mut rt, "wf-uses-scene-wf-eros");
        assert!(rt.find("wf-use-for-scene-wf-eros").is_some());
        let before = rt.state.workflows.len();
        press(&mut rt, "wf-dup-scene-wf-eros");
        assert_eq!(rt.state.workflows.len(), before + 1);
        rt.update(|s, _| s.page = Page::Workflows);
        frames(&mut rt, 5);
        press(&mut rt, "wf-ren-scene-wf-eros");
        assert_eq!(rt.state.rename_tab_id.as_deref(), Some("scene-wf-eros"));
        rt.update(|s, _| s.rename_tab_id = None);
        // P on a focused card pins it, as in Create's chooser.
        let id = "scene-wf-recipe".to_string();
        rt.update(move |s, _| {
            workflow_chooser::row_keys(
                s,
                &id,
                &KeyEvent { key: Key::Text("p".into()), mods: Default::default() },
            );
        });
        assert!(rt.state.quick_pins.iter().any(|p| p == "scene-wf-recipe"));
    }

    #[test]
    fn workflows_page_search_covers_both_and_clears() {
        let mut rt = workflows_runtime((1440.0, 900.0), scene_workflows_library);
        rt.update(|s, _| s.workflow_search.replace_text("krea"));
        frames(&mut rt, 5);
        assert!(rt.find("wf-card-scene-wf-krea").is_some());
        assert!(rt.find("wf-card-scene-wf-recipe").is_none());
        let (ready, waiting) = workflows_page::built_ins(&rt.state, "krea");
        assert!(
            ready.iter().any(|(w, _)| w.id.contains("krea")) || waiting.iter().any(|(w, _, _)| w.id.contains("krea")),
            "built-in workflows are searched too"
        );
        // A search shows every group even with a filter set.
        rt.update(|s, _| {
            s.workflows_group = Some(3);
            s.workflow_search.replace_text("sdxl");
        });
        frames(&mut rt, 5);
        assert!(rt.find("preset-tile-starter-sdxl").is_some());
        rt.update(|s, _| s.workflow_search.replace_text("zzz-nothing"));
        frames(&mut rt, 5);
        assert!(rt.find("workflows-nothing").is_some());
        press(&mut rt, "workflows-clear-search");
        assert!(rt.state.workflow_search.text.is_empty());
        frames(&mut rt, 3);
        assert!(rt.find("wf-card-scene-wf-krea").is_some());
    }

    #[test]
    fn workflows_page_group_filters_built_ins() {
        let mut rt = workflows_runtime((1440.0, 900.0), scene_workflows_library);
        assert!(rt.find("preset-tile-starter-sdxl").is_some());
        tap(&mut rt, "wf-group-upscale");
        assert_eq!(rt.state.workflows_group, Some(3));
        assert!(rt.find("preset-tile-starter-sdxl").is_none());
        assert!(rt.find("preset-tile-starter-upscale").is_some());
        tap(&mut rt, "wf-group-all");
        assert_eq!(rt.state.workflows_group, None);
    }

    #[test]
    fn workflows_page_without_own_workflows_leads_with_starters() {
        let rt = workflows_runtime((1220.0, 1390.0), |s| {
            s.appearance = AppearanceMode::Dark;
            s.page = Page::Workflows;
            s.workflows.retain(|w| w.source == comfy_core::types::WorkflowSource::Starter);
        });
        let built_in = rt.presented("wf-built-in").expect("built-in").0;
        let empty = rt.presented("workflows-empty").expect("empty note").0;
        assert!(built_in[1] < empty[1]);
        assert!(rt.find("preset-tile-starter-sdxl").is_some());
    }

    // --- Docked Create panel (saved profile: Compare or Single, panel docked) ---

    fn docked_panel_rt(size: (f32, f32), setup: fn(&mut StudioApp)) -> Runtime<StudioApp> {
        let mut rt = Runtime::new(StudioApp::init(), view, size, Env::new(true, 1.0));
        rt.on_key = Some(on_key);
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt.update(|s, _| setup(s));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<StudioApp>) {
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn tap(rt: &mut Runtime<StudioApp>, key: &str) {
        let target = key.to_string();
        rt.update(move |_, tx| tx.scroll_into_view(target));
        settle(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} mounted"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn hit(rt: &mut Runtime<StudioApp>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn type_text(rt: &mut Runtime<StudioApp>, text: &str) {
        for ch in text.chars() {
            rt.key(KeyEvent {
                key: Key::Text(ch.to_string()),
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        settle(rt);
    }

    fn focused_key(rt: &Runtime<StudioApp>) -> Option<String> {
        rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
    }

    fn key_count(rt: &Runtime<StudioApp>, key: &str) -> usize {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some(key))
            .count()
    }

    #[test]
    fn continuous_generation_rolls_the_scene_after_each_completion() {
        let mut rt = test_runtime();
        rt.update(|s, _| {
            scene_illustration(s);
            s.toggle_random(6);
            s.toggle_random(7);
            s.set_generate_forever(true, 0.);
        });
        let first = rt.state.queue[0].clone();
        let action = rt.state.sheet.edits[6].text.clone();
        let location = rt.state.sheet.edits[7].text.clone();
        for n in 1..160 {
            rt.frame(n as f64 * 0.05);
            if rt.state.queue.first().is_some_and(|job| job.prompt_id != first.prompt_id) {
                break;
            }
        }
        let second = &rt.state.queue[0];
        assert_ne!(first.prompt_id, second.prompt_id);
        assert_ne!(state::take_seed(&first.prompt), state::take_seed(&second.prompt));
        assert_ne!(rt.state.sheet.edits[6].text, action);
        assert_ne!(rt.state.sheet.edits[7].text, location);
        for job in [&first, second] {
            assert!(job.summary.contains("botanist, round glasses, linen apron, rolled sleeves"));
            assert!(job.summary.contains("waist up, three-quarter view"));
        }
        tap(&mut rt, "generate-forever");
        assert!(!rt.state.auto_queue);
    }

    #[test]
    fn illustration_fields_edit_the_submitted_prompt() {
        let mut rt = test_runtime();
        tap(&mut rt, "open-fields");
        tap(&mut rt, "assets-outfit");
        tap(&mut rt, "browse-assets");
        tap(&mut rt, "library-search");
        type_text(&mut rt, "apron");
        tap(&mut rt, "asset-1-0");
        assert!(rt.state.prompt_edit.text.contains("linen apron"));
        tap(&mut rt, "random-pose");
        assert!(rt.state.sheet.random[2]);
        tap(&mut rt, "field-character");
        type_text(&mut rt, "observ");
        assert!(rt.find("tag-sug-0").is_some());
        hit(&mut rt, Key::Tab);
        assert!(rt.state.sheet.edits[0].text.contains("observatory"));
        tap(&mut rt, "field-expression");
        type_text(&mut rt, "smile");
        rt.key(KeyEvent { key: Key::Up, mods: Mods { ctrl: true, ..Default::default() } });
        settle(&mut rt);
        assert!(rt.state.prompt_edit.text.contains("(smile:1.1)"));
        tap(&mut rt, "segment-Full prompt");
        assert!(rt.find("field-expression").is_none());
        tap(&mut rt, "segment-Fields");
        assert!(rt.state.sheet.random[2]);
        tap(&mut rt, "generate-button");
        assert!(rt.state.queue[0].summary.contains("linen apron"));
        assert!(rt.state.queue[0].summary.contains("(smile:1.1)"));
        rt.set_viewport((920., 640.), 1.);
        settle(&mut rt);
        rt.update(|_, tx| tx.scroll_into_view("sheet-cell-5"));
        settle(&mut rt);
        tap(&mut rt, "field-composition");
        type_text(&mut rt, "wide");
        assert!(rt.state.prompt_edit.text.ends_with("wide"));
        tap(&mut rt, "assets-location");
        tap(&mut rt, "asset-option-0");
        assert!(rt.state.prompt_edit.text.ends_with("inside an old bookshop"));
        tap(&mut rt, "field-action");
        type_text(&mut rt, "reading");
        assert!(rt.state.prompt_edit.text.ends_with("wide, reading, inside an old bookshop"));
        tap(&mut rt, "sheet-compact");
        assert!(rt.find("open-fields").is_some());
    }

    #[test]
    fn new_prompt_focuses_the_end_in_both_create_layouts() {
        for (size, docked) in [((1220.0, 1390.0), true), ((920.0, 640.0), false)] {
            let mut rt = test_runtime();
            rt.set_viewport(size, 1.0);
            rt.update(move |s, _| {
                scene_create_panel(s, false, false);
                s.panel_feed = docked;
                s.prompt_edit.replace_text("my subject");
                s.negative_edit.replace_text("my exclusions");
                s.update_control_value("5", "steps", serde_json::json!(37));
            });
            frames(&mut rt, 30);
            assert_eq!(rt.find("create-panel").is_some(), docked);
            assert_eq!(key_count(&rt, "new-prompt"), 1, "{size:?}");
            tap(&mut rt, "new-prompt");
            let starter = "@sl0p, masterpiece, highres, absurdres, newest, best quality, score_7, ";
            let edit = &rt.state.prompt_edit;
            assert!(edit.focused);
            assert_eq!(edit.text, starter);
            assert_eq!((edit.anchor, edit.focus), (starter.len(), starter.len()));
            assert_eq!(rt.state.negative_edit.text, "lowres, bad anatomy, text, cropped");
            let graph = &rt.state.active_workflow().unwrap().prompt;
            assert_eq!(graph["5"].inputs["steps"], 37);
            assert_eq!(graph["2"].inputs["text"], starter);
            rt.paste("safe harbor, safety");
            settle(&mut rt);
            assert_eq!(rt.state.prompt_edit.text, format!("{starter}safe harbor, safety"));
            rt.state.prompt_edit.undo();
            rt.state.prompt_edit.undo();
            rt.state.negative_edit.undo();
            assert_eq!(rt.state.prompt_edit.text, "my subject");
            assert_eq!(rt.state.negative_edit.text, "my exclusions");
        }
    }

    #[test]
    fn new_prompt_uses_saved_starters_and_the_loaded_lora_switches() {
        let mut s = StudioApp::init();
        scene_server_workflows(&mut s);
        let a = "srv-janima-bunny";
        let b = "srv-krea2-ollie";
        for (id, positive, negative) in [
            (a, "@sl0p, masterpiece, ", "blurry"),
            (b, "manga_sketch, vibrant colors, ", ""),
        ] {
            let w = s.workflows.iter_mut().find(|w| w.id == id).unwrap();
            w.server = Some("http://demo-server.test:8188".into());
            w.prompt.get_mut("2").unwrap().inputs.insert("text".into(), positive.into());
            w.prompt.get_mut("3").unwrap().inputs.insert("text".into(), negative.into());
            let saved = w.clone();
            s.prompt_templates.insert(id.into(), state::PromptTemplate::of(&saved.prompt));
            s.capture_baseline(&saved);
        }
        s.reload_active_workflow_fields();
        s.toggle_lora("8");
        s.new_prompt();
        assert_eq!(s.prompt_edit.text, "masterpiece, ");
        s.pick_workflow(b);
        assert_eq!(s.prompt_edit.text, "manga_sketch, vibrant colors, ");
        assert_eq!(s.negative_edit.text, "");
        s.negative_edit.replace_text("edited");
        s.new_prompt();
        assert_eq!(s.negative_edit.text, "");
        s.prompt_edit.insert("safe harbor, safety");
        s.pick_workflow(a);
        assert_eq!(s.prompt_edit.text, "@sl0p, masterpiece, safe harbor, safety");
        assert_eq!(s.negative_edit.text, "blurry");
        s.new_prompt();
        assert_eq!(s.prompt_edit.text, "@sl0p, masterpiece, ");
        assert!(s.effective_run_summary().pristine);

        // A saved subject loads on an untouched switch. Starting over there
        // must still leave the next workflow's starter ready for typing.
        s.pick_workflow("srv-janima-clean");
        assert!(s.prompt_edit.text.contains("observatory dome"));
        s.new_prompt();
        s.pick_workflow(b);
        assert_eq!(s.prompt_edit.text, "manga_sketch, vibrant colors, ");
        assert!(s.effective_run_summary().pristine);
    }

    #[test]
    fn new_prompt_omits_safe_and_the_saved_subject_until_explicit_restore() {
        let mut s = StudioApp::init();
        scene_server_workflows(&mut s);
        let saved = "masterpiece, safe, a lighthouse";
        let tpl = s.prompt_templates.get_mut(&s.active_workflow_id).unwrap();
        tpl.positive = saved.into();
        tpl.head = comfy_core::prompt_head::template_head(saved).into();
        s.new_prompt();
        assert_eq!(s.prompt_edit.text, "@sl0p, masterpiece, ");
        s.prompt_edit.replace_text("");
        s.negative_edit.replace_text("");
        s.update_control_value("5", "steps", serde_json::json!(31));
        s.pick_workflow("srv-janima-bunny");
        assert!(s.prompt_edit.text.is_empty() && s.negative_edit.text.is_empty());
        s.use_workflow_prompt();
        assert_eq!(s.prompt_edit.text, saved);
    }

    fn control_id(rt: &Runtime<StudioApp>, key: &str) -> String {
        let s = &rt.state;
        let wf = s.active_workflow().expect("active workflow");
        s.controls(wf)
            .iter()
            .find(|c| c.key == key)
            .unwrap_or_else(|| panic!("{key} control"))
            .id
            .clone()
    }

    /// Generate sits inside the panel and the window, whatever the panel holds.
    fn assert_footer_clear(rt: &Runtime<StudioApp>, size: (f32, f32), what: &str) {
        let panel = rt.presented("create-panel").expect("panel").0;
        let generate = rt.presented("generate-button").expect("generate").0;
        assert!(
            generate[0] >= panel[0] - 0.5 && generate[0] + generate[2] <= panel[0] + panel[2] + 0.5,
            "{what}: Generate {generate:?} outside panel {panel:?}"
        );
        assert!(
            generate[1] + generate[3] <= size.1 + 0.5 && generate[1] >= 0.0,
            "{what}: Generate {generate:?} off a {size:?} window"
        );
    }

    #[test]
    fn docked_panel_leads_with_workflow_and_keeps_one_editor_per_setting() {
        for size in [(1220.0, 1390.0), (1440.0, 900.0), (920.0, 640.0)] {
            let mut rt = docked_panel_rt(size, |s| scene_create_panel(s, false, false));
            assert!(!rt.state.single_view && rt.state.panel_feed);

            // All controls closed: the essentials, nothing from the long list.
            for key in [
                "panel-head",
                "panel-workflow",
                "chip-model",
                "positive-prompt-field",
                "panel-avoid",
                "panel-avoid-preview",
                "chip-size",
                "panel-aspects",
                "panel-lora-8",
                "panel-lora-add",
                "chip-quality",
                "batch-runs-cycle",
                "chip-seed",
                "panel-advanced",
                "settings-all-controls",
                "chip-changes",
            ] {
                assert!(rt.find(key).is_some(), "{key} at {size:?}");
            }
            assert!(rt.find("negative-prompt-field").is_none(), "Avoid starts folded");
            assert!(rt.find("controls-filter").is_none());
            assert_footer_clear(&rt, size, "closed");
            // The workflow sits above the prompt, the model right under it.
            let wf_y = rt.presented("panel-workflow").unwrap().0[1];
            let model_y = rt.presented("chip-model").unwrap().0[1];
            let prompt_y = rt.presented("positive-prompt-field").unwrap().0[1];
            assert!(wf_y < model_y && model_y < prompt_y, "{size:?}");

            // All controls open: the filter, but no second model, LoRA or size editor.
            tap(&mut rt, "settings-all-controls");
            assert!(rt.state.panel_controls_open);
            assert!(rt.find("controls-filter").is_some());
            let model_sel = format!("tune-sel-{}-trigger", control_id(&rt, "ckpt_name"));
            let width_slider = format!("slider-{}", control_id(&rt, "width"));
            assert!(rt.find(&model_sel).is_none(), "model edited once, in the header");
            assert!(rt.find(&width_slider).is_none(), "size edited once, by aspect");
            assert_eq!(key_count(&rt, "num-lora-8"), 1, "one LoRA strength field");
            assert!(rt.find(&format!("slider-{}", control_id(&rt, "steps"))).is_some());
            assert_footer_clear(&rt, size, "open");

            // The filter and Show advanced still reach every input.
            rt.update(|s, _| s.controls_filter.replace_text("ckpt"));
            settle(&mut rt);
            assert!(rt.find(&model_sel).is_some(), "filter finds the model input");
            rt.update(|s, _| {
                s.controls_filter.replace_text("");
                s.section_all_open = true;
            });
            settle(&mut rt);
            assert!(rt.find(&model_sel).is_some(), "Show advanced lists every node");
            assert!(rt.find(&width_slider).is_some());

            // Closing again saves the choice and drops the list.
            rt.update(|s, _| s.section_all_open = false);
            tap(&mut rt, "settings-all-controls");
            assert!(!rt.state.panel_controls_open);
            assert!(rt.find("controls-filter").is_none());
        }
    }

    #[test]
    fn docked_panel_names_seed_mode_once_and_keeps_every_seed_edit() {
        let seed_behavior = |rt: &Runtime<StudioApp>| {
            rt.elements().iter().filter(|e| e.label.as_deref() == Some("Seed behavior")).count()
        };
        let mut rt = docked_panel_rt((1440.0, 900.0), |s| scene_create_panel(s, true, false));
        assert!(rt.find("controls-filter").is_some(), "All controls open");
        assert_eq!(seed_behavior(&rt), 0, "the panel's Seed cell is the one mode switch");
        // The seed value stays editable in the list, found by the filter too.
        let seed_id = control_id(&rt, "seed");
        rt.update(|s, _| s.controls_filter.replace_text("seed"));
        settle(&mut rt);
        assert!(rt.find(&format!("seed-dice-{seed_id}")).is_some(), "seed value in the list");
        rt.update(|s, _| s.controls_filter.replace_text(""));
        settle(&mut rt);

        // From the keyboard: the Seed cell opens Advanced with the mode and value.
        rt.update(|_, tx| tx.focus("chip-seed", false));
        settle(&mut rt);
        hit(&mut rt, Key::Enter);
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"));
        assert!(rt.find("segment-Fixed").is_some(), "mode in Advanced");
        tap(&mut rt, "segment-Fixed");
        assert_eq!(rt.state.seed_mode, SeedMode::Fixed);
        hit(&mut rt, Key::Escape);
        assert!(rt.state.open_chip.is_none());
    }

    #[test]
    fn docked_panel_lists_two_pass_sampling_by_pass() {
        let mut rt = docked_panel_rt((1220.0, 1390.0), scene_create_panel_passes);
        assert!(rt.state.panel_controls_open);
        assert!(rt.find("controls-pass-76").is_some() && rt.find("controls-pass-92").is_some());
        let first = rt.presented("controls-pass-76").unwrap().0[1];
        let second = rt.presented("controls-pass-92").unwrap().0[1];
        assert!(first < second, "first pass listed first");
        // The width, height and model file the panel edits above are not repeated.
        assert!(rt.find(&format!("slider-{}", control_id(&rt, "width"))).is_none());
        assert!(rt.find(&format!("tune-sel-{}-trigger", control_id(&rt, "unet_name"))).is_none());

        // Advanced opens beside the panel with a block per pass.
        tap(&mut rt, "panel-advanced");
        assert_eq!(rt.state.open_chip.as_deref(), Some("settings"));
        assert_eq!(rt.state.chip_anchor.as_deref(), Some("panel-advanced"));
        assert!(rt.find("settings-pass-76").is_some() && rt.find("settings-pass-92").is_some());
        let card = rt.presented("chip-popover").unwrap().0;
        let panel = rt.presented("create-panel").unwrap().0;
        assert!(card[0] + card[2] <= panel[0] + 0.5, "Advanced {card:?} beside {panel:?}");
        assert!(card[1] >= 0.0 && card[1] + card[3] <= 1390.5);
        hit(&mut rt, Key::Escape);
        assert!(rt.state.open_chip.is_none());
    }

    #[test]
    fn docked_panel_edits_by_pointer_and_keyboard() {
        let mut rt = docked_panel_rt((1440.0, 900.0), |s| scene_create_panel(s, false, true));
        assert!(rt.state.single_view && rt.state.panel_single);

        // Avoid: Enter on the folded row opens it with the caret in the field.
        let saved_avoid = rt.state.negative_edit.text.clone();
        assert!(!saved_avoid.is_empty());
        rt.update(|_, tx| tx.focus("panel-avoid", false));
        settle(&mut rt);
        hit(&mut rt, Key::Enter);
        assert!(rt.state.panel_avoid_open);
        assert!(rt.state.negative_edit.focused, "focus {:?}", focused_key(&rt));
        rt.update(|s, _| {
            let end = s.negative_edit.text.len();
            s.negative_edit.focus = end;
            s.negative_edit.anchor = end;
        });
        type_text(&mut rt, ", sepia");
        assert_eq!(rt.state.negative_edit.text, format!("{saved_avoid}, sepia"));
        assert!(rt.state.negative_changed());
        assert!(rt.find("chip-avoid-dot").is_some(), "edited Avoid is marked");
        // Esc leaves the field; the opened row stays open.
        hit(&mut rt, Key::Escape);
        assert!(!rt.state.negative_edit.focused);
        assert!(rt.find("negative-prompt-field").is_some());
        tap(&mut rt, "panel-avoid");
        assert!(!rt.state.panel_avoid_open);
        assert!(rt.find("panel-avoid-preview").is_some());

        // Aspect: one press sets both edges.
        tap(&mut rt, "panel-aspect-1:1");
        let dims = |rt: &Runtime<StudioApp>| {
            let s = &rt.state;
            let wf = s.active_workflow().unwrap();
            let c = s.controls(wf);
            let get = |k: &str| c.iter().find(|c| c.key == k).and_then(|c| c.value.as_i64());
            (get("width"), get("height"))
        };
        assert_eq!(dims(&rt), (Some(1024), Some(1024)));

        // LoRA strength: type a value into the card's field.
        tap(&mut rt, "num-lora-8");
        assert!(rt.state.number_target.is_some());
        rt.update(|s, _| s.number_edit.replace_text(""));
        type_text(&mut rt, "0.55");
        hit(&mut rt, Key::Enter);
        let strength = {
            let s = &rt.state;
            s.workflow_loras(s.active_workflow().unwrap())[0].2
        };
        assert!((strength - 0.55).abs() < 1e-6, "strength {strength}");

        // Quality and images are radios with their own keys.
        tap(&mut rt, "chip-quality-0");
        assert_eq!(
            rt.state.effective_run_summary().quality,
            comfy_core::models::Quality::Draft
        );
        tap(&mut rt, "batch-runs-cycle-2");
        assert_eq!(rt.state.batch_runs, 4);

        // The workflow row opens the searchable chooser from the keyboard and
        // hands focus back when it closes.
        rt.update(|_, tx| tx.focus("panel-workflow", false));
        settle(&mut rt);
        hit(&mut rt, Key::Enter);
        assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"));
        assert_eq!(rt.state.chip_anchor.as_deref(), Some("panel-workflow"));
        hit(&mut rt, Key::Escape);
        assert!(rt.state.open_chip.is_none());
        assert_eq!(focused_key(&rt).as_deref(), Some("panel-workflow"));

        // One Add action opens the LoRA search inside the panel.
        tap(&mut rt, "panel-lora-add");
        assert!(rt.state.lora_add_open);
        assert!(rt.find("panel-lora-search").is_some());
        tap(&mut rt, "panel-lora-add");
        assert!(!rt.state.lora_add_open);
    }

    #[test]
    fn docked_panel_footer_and_select_popovers_stay_usable() {
        for size in [(1220.0, 1390.0), (1440.0, 900.0), (920.0, 640.0)] {
            let mut rt = docked_panel_rt(size, |s| scene_create_panel(s, true, false));
            // An edit shows in the change chip; Reset and Run as saved are one press away.
            rt.update(|s, _| {
                let wf = s.active_workflow().cloned().unwrap();
                let c = s.controls(&wf).iter().find(|c| c.key == "steps").cloned().unwrap();
                let next = c.value.as_u64().unwrap_or(20) + 4;
                s.update_control_value(&c.node_id, &c.key, serde_json::json!(next));
            });
            settle(&mut rt);
            assert!(!rt.state.effective_run_summary().pristine);
            assert_footer_clear(&rt, size, "edited");
            tap(&mut rt, "chip-changes");
            assert_eq!(rt.state.open_chip.as_deref(), Some("changes"));
            assert!(rt.find("reset-to-saved").is_some() && rt.find("run-as-saved").is_some());
            tap(&mut rt, "reset-to-saved");
            settle(&mut rt);
            assert!(rt.state.effective_run_summary().pristine, "{size:?}");
            if rt.state.open_chip.is_some() {
                hit(&mut rt, Key::Escape);
            }

            // A Select in All controls opens, survives idle frames (the panel
            // body is memoised), and a choice lands and closes it.
            let sampler = format!("tune-sel-{}", control_id(&rt, "sampler_name"));
            rt.update(|_, tx| tx.scroll_into_view(format!("{sampler}-trigger")));
            settle(&mut rt);
            tap(&mut rt, &format!("{sampler}-trigger"));
            assert_eq!(rt.state.open_select.as_deref(), Some(sampler.as_str()), "{size:?}");
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
            assert!(rt.find(&format!("{sampler}-content")).is_some(), "menu after idle frames");
            let sampler_now = |rt: &Runtime<StudioApp>| {
                let s = &rt.state;
                s.controls(s.active_workflow().unwrap())
                    .iter()
                    .find(|c| c.key == "sampler_name")
                    .and_then(|c| c.value.as_str().map(str::to_owned))
            };
            let before = sampler_now(&rt);
            tap(&mut rt, "option1");
            assert!(rt.state.open_select.is_none());
            assert!(rt.find(&format!("{sampler}-content")).is_none());
            assert_ne!(sampler_now(&rt), before, "the chosen sampler lands");

            // Stop shares the footer with Generate while a run is going.
            rt.update(|s, _| {
                s.queue.push(state::QueuedJob {
                    prompt_id: "panel-run".into(),
                    workflow_name: "JANIMA Anima - BunnySlop HiRes".into(),
                    state: comfy_core::jobs::JobState::Running {
                        step: 3,
                        max: 24,
                        node: None,
                    },
                    ..Default::default()
                })
            });
            settle(&mut rt);
            assert!(rt.find("stop-button").is_some());
            let stop = rt.presented("stop-button").unwrap().0;
            assert!(stop[1] + stop[3] <= size.1 + 0.5);
            assert_footer_clear(&rt, size, "running");
        }
    }
}
