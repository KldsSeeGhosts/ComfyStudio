// Hide the console window on Windows release builds while keeping `--snap` / `--tree` CLI output in debug builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod dialogs;
mod graph_view;
mod icons;
mod library_views;
mod manager_views;
mod shell_ui;
mod state;
mod studio_view;
mod theme;

use dialogs::mount_dialogs;
use graph_view::build_node_graph_mode;
use library_views::{build_gallery_page, build_workflows_page};
use manager_views::{build_manager_page, build_server_page};
use rune::{App, AppSpec, Chrome, Cx, El, KeyEvent, Spring, Tx, col, row, scene_clock, text};
use rune_kit::ControlSize;
use rune_kit::shell::{self, PaneMotion, SidebarPeek, SidebarToggle, SplitView};
use shell_ui::{build_sidebar, build_toolbar, build_workflow_tab_bar};
use state::{ActiveRunPhase, ManagerSection, Page, StudioApp, WorkspaceMode};
use studio_view::{build_inspector, build_studio_app_mode};
use theme::{AppearanceMode, StudioTheme};

fn view(s: &StudioApp, cx: &mut Cx<StudioApp>) -> El {
    let dark = s.appearance.resolve(cx.system_dark());
    let t = StudioTheme::build(dark);
    let k = &t.kit;
    let mut layer: Vec<El> = Vec::new();

    let tab_viewport_w = cx.layout_size("main-pane").map(|sz| sz[0]);

    let main_body = match s.page {
        Page::Studio => {
            let tab_bar = build_workflow_tab_bar(s, &t, tab_viewport_w, &mut layer);
            let inner = match s.workspace_mode {
                WorkspaceMode::App => build_studio_app_mode(s, &t, &mut layer),
                WorkspaceMode::Graph => build_node_graph_mode(s, &t),
            };
            col()
                .key("main-pane")
                .w_full()
                .h_full()
                .min_h(0.0)
                .child(tab_bar)
                .child(inner)
        }
        Page::Gallery => build_gallery_page(s, &t),
        Page::Workflows => build_workflows_page(s, &t),
        Page::Manager => build_manager_page(s, &t),
        Page::Server => build_server_page(s, &t),
    };

    let main_with_banner = if let Some(msg) = &s.status_banner {
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(
                row()
                    .key("status-banner")
                    .w_full()
                    .px(14.0)
                    .py(6.0)
                    .fill(k.c.layer_02)
                    .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_base)
                    .center_y()
                    .child(text(msg.clone()).font(k.ty.small).color(k.c.text_base)),
            )
            .child(main_body)
    } else {
        main_body
    };

    let toolbar = build_toolbar(s, &t, &mut layer);
    let sidebar = build_sidebar(s, &t);

    let mut split = SplitView::new(main_with_banner)
        .sidebar(&s.sidebar, |s: &mut StudioApp| &mut s.sidebar, sidebar)
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(8.0)
        .toolbar_in_panel()
        .sidebar_padding(18.0, 10.0)
        .sidebar_toggle(
            SidebarToggle::new()
                .size(ControlSize::Large)
                .past_lights(16.0)
                .edge(18.0)
                .gap(4.0)
                .in_header(),
        )
        .pane_motion(
            PaneMotion::new()
                .spring(Spring::new(0.28, 0.0))
                .scale_with_width(480.0, 0.15, 0.28)
                .fade_tail(0.15),
        )
        .sidebar_peek(
            SidebarPeek::new()
                .edge(16.0, std::time::Duration::from_millis(40))
                .toggle_delay(std::time::Duration::from_millis(80))
                .below(56.0),
        )
        .reduced_motion(cx.is_reduced_motion());

    if s.page == Page::Studio {
        let inspector = build_inspector(s, &t, &mut layer);
        split = split.inspector(&s.inspector, |s: &mut StudioApp| &mut s.inspector, inspector);
    }

    let base = split.build(k);
    mount_dialogs(s, &t, &mut layer);
    rune_kit::root(base, layer)
}

fn on_key(s: &mut StudioApp, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) || (ev.is_command('s') && ev.mods.alt) {
        s.sidebar.toggle();
        return true;
    }
    if ev.is_command('i') && ev.mods.alt {
        s.inspector.toggle();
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
    if ev.is_command('\r') {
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

const SCENES: &[(&str, fn(&mut StudioApp))] = &[
    ("studio-live", scene_studio_live),
    ("studio-light", scene_studio_light),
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

fn main() {
    rune::set_app_id("com.kidsseeghosts.comfy-studio");
    let _ = rune::set_app_icon(include_bytes!("../../../src-tauri/icons/icon.png").to_vec());
    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: Some((16.0, 25.0)),
        drag_regions: true,
    };
    let spec = AppSpec {
        min_size: Some((920.0, 640.0)),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Comfy Studio", (1440.0, 900.0), StudioApp::init, view)
    };
    App::new(spec).chrome(chrome).run();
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
        assert!(rt.find("workflow-tabs-bar").is_some());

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
}
