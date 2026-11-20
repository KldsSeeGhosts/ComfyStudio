// Hide the console window on Windows release builds while keeping `--snap` / `--tree` CLI output in debug builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[allow(dead_code)]
mod brand;
#[allow(dead_code)]
mod pixel_icons;
mod composer;
mod controls;
mod dialogs;
mod graph_view;
mod icons;
mod library_views;
mod manager_views;
mod scenes;
mod settings;
mod shell_ui;
mod shortcuts;
mod stage;
mod state;
mod studio_view;
mod theme;
mod ui;
mod viewer;

use dialogs::mount_dialogs;
use graph_view::build_node_graph_mode;
use library_views::{build_gallery_page, build_workflows_page};
use manager_views::{build_manager_page, build_server_page};
use rune::{App, AppSpec, Chrome, Cx, El, Key, KeyEvent, Tx, col, row, scene_clock, text};
use rune_kit::shell;
use shell_ui::{build_rail, build_sidebar_overlay, build_topbar};
use state::{ActiveRunPhase, ManagerSection, Page, StudioApp, WorkspaceMode};
use studio_view::build_studio_app_mode;
use theme::{AppearanceMode, StudioTheme, Type};
use ui::{ToastAction, ToastItem, ToastTone};

fn view(s: &StudioApp, cx: &mut Cx<StudioApp>) -> El {
    let dark = s.appearance.resolve(cx.system_dark());
    let t = StudioTheme::build(dark);
    let p = &t.p;
    let mut layer: Vec<El> = Vec::new();

    let main_body = match s.page {
        Page::Studio => {
            let inner = match s.workspace_mode {
                WorkspaceMode::App => {
                    build_studio_app_mode(s, &t, cx.is_reduced_motion(), &mut layer)
                }
                WorkspaceMode::Graph => build_node_graph_mode(s, &t),
            };
            row()
                .key("main-pane")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(inner))
        }
        Page::Gallery => build_gallery_page(s, &t),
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
            .fill(p.panel)
            .child(
                row()
                    .key("status-banner")
                    .w_full()
                    .px(16.0)
                    .py(8.0)
                    .fill(p.deep)
                    .center_y()
                    .child(
                        rune::el().size(6.0, 6.0).radius(3.0).fill(p.brass).mr(10.0),
                    )
                    .child(text(msg.clone()).font(Type::SMALL).color(p.muted)),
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
            .fill(p.panel)
            .child(main_body)
    };

    let topbar = build_topbar(s, &t, cx.chrome_insets(), &mut layer);
    let rail = build_rail(s, &t);

    let workspace = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(rail)
        .child(main_with_banner);

    let base = col()
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(topbar)
        .child(workspace);

    // After the page's own overlays, so the switcher is never behind the Tune drawer.
    if let Some(switcher) = build_sidebar_overlay(s, &t) {
        layer.push(switcher);
    }
    viewer::mount_fullscreen_viewer(s, &t, cx.is_reduced_motion(), &mut layer);
    mount_dialogs(s, &t, &mut layer);

    if !s.toasts.is_empty() {
        let items: Vec<ToastItem> = s
            .toasts
            .iter()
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
                        };
                        s.run_toast_action(mapped);
                    },
                )),
        );
    }

    rune_kit::root(base, layer)
}

fn on_key(s: &mut StudioApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let modal_open = s.service_confirm_action.is_some()
        || s.delete_confirm_id.is_some()
        || s.rename_tab_id.is_some()
        || s.shortcut_sheet_open
        || s.save_dialog_open
        || s.settings_open
        || s.palette_open;
    if ev.key == Key::Escape && modal_open {
        if s.dismiss_top_overlay() {
            return true;
        }
    }
    if s.viewer_fullscreen {
        if ev.key == Key::Escape {
            viewer::close_fullscreen_viewer(s, tx);
            return true;
        }
        if ev.key == Key::Left {
            viewer::step_fullscreen_result(s, -1);
            return true;
        }
        if ev.key == Key::Right {
            viewer::step_fullscreen_result(s, 1);
            return true;
        }
        if (ev.is_command('f') && ev.mods.shift)
            || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt)
        {
            viewer::close_fullscreen_viewer(s, tx);
            return true;
        }
    }
    if ev.key == Key::Escape {
        if s.dismiss_top_overlay() {
            return true;
        }
    }
    if matches!(&ev.key, Key::Text(t) if t == "?" && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt)
        && !s.prompt_edit.focused
        && !s.negative_edit.focused
        && !s.palette_open
        && !s.save_dialog_open
        && !s.settings_open
        && s.rename_tab_id.is_none()
        && s.delete_confirm_id.is_none()
    {
        s.shortcut_sheet_open = !s.shortcut_sheet_open;
        return true;
    }
    if ev.is_command('e') {
        s.tune_drawer_open = !s.tune_drawer_open;
        s.inspector.set_open(false);
        return true;
    }
    if ev.is_command('b') && !ev.mods.shift && !ev.mods.alt {
        s.sidebar.toggle();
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
        && !s.prompt_edit.focused
        && !s.negative_edit.focused
        && !s.controls_filter.focused
        && s.number_target.is_none()
    {
        let delta = if ev.key == Key::Left { -1 } else { 1 };
        viewer::step_fullscreen_result(s, delta);
        // Bring the newly selected tile into view; it may be scrolled off screen.
        if let Some(pid) = s
            .selected_result_id
            .as_ref()
            .and_then(|id| s.results.iter().find(|r| &r.id == id))
            .map(|r| r.prompt_id.clone())
        {
            tx.scroll_into_view(format!("filmstrip-{pid}"));
        }
        return true;
    }
    if (ev.is_command('f') && ev.mods.shift)
        || (matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt)
            && s.page == Page::Studio
            && s.workspace_mode == WorkspaceMode::App
            && !s.palette_open
            && !s.settings_open
            && !s.save_dialog_open)
    {
        viewer::open_fullscreen_viewer(s, tx);
        return true;
    }
    if shell::is_sidebar_toggle(ev) || (ev.is_command('s') && ev.mods.alt) {
        s.sidebar.toggle();
        return true;
    }
    if ev.is_command('i') && ev.mods.alt {
        s.tune_drawer_open = !s.tune_drawer_open;
        s.inspector.set_open(false);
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
    if ev.is_command('g') {
        s.page = Page::Studio;
        s.workspace_mode = match s.workspace_mode {
            WorkspaceMode::App => WorkspaceMode::Graph,
            WorkspaceMode::Graph => WorkspaceMode::App,
        };
        return true;
    }
    if ev.is_command('\r') || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl)) {
        s.generate(scene_clock().now);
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
fn scene_studio_live(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.select_workflow("starter-anima");
    s.queue.push(state::QueuedJob {
        prompt_id: "live-01".into(),
        workflow_name: "Anima Portrait + LoRA".into(),
        summary: "1girl, solo, observatory dome, starlight, brass telescope".into(),
        running: true,
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "live-01".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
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
        running: true,
    });
    s.run_phase = ActiveRunPhase::Running {
        prompt_id: "live-fs-01".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
}

fn scene_studio_empty(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.page = Page::Studio;
    s.workspace_mode = WorkspaceMode::App;
    s.results.clear();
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
    ("studio-live", scene_studio_live),
    ("studio-light", scene_studio_light),
    ("studio-sidebar", scene_studio_sidebar),
    ("studio-fullscreen", scene_studio_fullscreen),
    ("studio-empty", scene_studio_empty),
    ("studio-tune", scene_studio_tune),
    ("studio-chip", scene_studio_chip),
    ("studio-settings", scene_studio_settings),
    ("node-graph", scene_node_graph),
    ("gallery", scene_gallery),
    ("manager", scene_manager),
    ("server", scene_server),
];

fn setup(s: &mut StudioApp, waker: rune::Waker) {
    s.setup_runtime(waker);
}

fn poll(s: &mut StudioApp, now: f64, tx: &mut Tx) -> bool {
    s.poll(now, tx)
}

fn rgba_to_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0); // filter type None
        raw.extend_from_slice(row);
    }
    let mut zlib = Vec::with_capacity(raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    let len = raw.len() as u16;
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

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
    rune::set_app_id("com.kidsseeghosts.comfy-studio");
    let _ = rune::set_app_icon(rgba_to_png(
        brand::SIZE as u32,
        brand::SIZE as u32,
        &brand::pixels(true),
    ));
    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: None,
        drag_regions: true,
    };
    let spec = AppSpec {
        fonts: theme::FONTS,
        families: (theme::SANS_FAMILY, "Cascadia Mono, Consolas"),
        min_size: Some((920.0, 640.0)),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Comfy Studio", (1440.0, 900.0), StudioApp::init, view)
    };
    App::new(spec)
        .chrome(chrome)
        .titlebar(rune::Titlebar::new(theme::TITLEBAR_HEIGHT))
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, Mods, Runtime};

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
        let mut new_res = rt.state.results.first().unwrap().clone();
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
    fn fullscreen_delete_confirm_renders_above_viewer_and_esc_closes_confirm_first() {
        let mut rt = test_runtime();
        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(0.05);
        assert!(rt.state.viewer_fullscreen);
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
}
