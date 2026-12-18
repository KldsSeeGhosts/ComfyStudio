//! Project and workspace navigation, status and the workflow switcher.

use crate::brand;
use crate::icons;
use crate::state::{ActiveRunPhase, Page, StudioApp, WorkspaceMode};
use crate::platform;
use crate::theme::{StudioTheme, Type, titlebar_height};
use crate::ui::{self, ButtonSize, ButtonVariant};
use comfy_core::types::ConnectionState;
use rune::{ChromeInsets, Color, Cursor, El, ScrollSpec, col, el, icon, memo, row, spacer, text};
use rune_kit::{Placement, Popover, scrim};

/// Width of the left icon rail.
pub const RAIL_WIDTH: f32 = 72.0;
/// Width of the floating workflow switcher.
const SWITCHER_WIDTH: f32 = 340.0;

/// The title strip, in three groups:
/// - leading: where you are. On Windows the app mark sits over the rail's column, then the
///   project and, off Create, the workflow as one path ("Main / Workflow").
/// - centre: Create or Graph, as two quiet tabs.
/// - trailing: what the page shows (the Compare and Single switch, favorites), then the
///   server status, which says nothing while all is well.
pub fn build_topbar(
    s: &StudioApp,
    t: &StudioTheme,
    chrome: ChromeInsets,
    is_full_screen: bool,
    layer: &mut Vec<El>,
) -> El {
    let p = &t.p;
    let mac = platform::mac();
    let mac_sidebar = mac && !s.mac_sidebar_hidden;
    // On a Mac the bar sits beside the sidebar, which holds the traffic lights. With the
    // sidebar hidden it starts after them (a preview run reserves where they would be).
    let lights_end = if cfg!(target_os = "macos") { chrome.leading } else { platform::TRAFFIC_LIGHTS_END };
    let lead_pad = if mac_sidebar {
        10.0
    } else if mac {
        lights_end + 10.0
    } else {
        chrome.leading
    };
    // Windows draws its caption buttons in the trailing inset; keep a step clear of them.
    let trail_pad = if chrome.trailing > 0.0 { chrome.trailing + 6.0 } else { 12.0 };
    let creating = s.page == Page::Studio && s.workspace_mode == WorkspaceMode::App;
    // Create omits the workflow path. Budget its labels against usable strip width,
    // including room for the longest project name and the Start ComfyUI action.
    let wide_min = if creating { lead_pad + 1020.0 + trail_pad } else { 1180.0 };
    let compact = memo::layout_with("topbar", move |[_, _, w, _]| w < wide_min).unwrap_or(false);
    // Inspection (brief 3.5): only the drag strip remains; window buttons are Rune
    // chrome in the reserved insets, so they stay reachable untouched.
    if s.inspecting_create() {
        return row()
            .key("topbar")
            .instant_changes()
            .window_drag()
            .w_full()
            .h(if is_full_screen { 0.0 } else { titlebar_height() })
            .center_y();
    }

    let mut leading_content = row().key("topbar-path").h_full().center_y().pl(lead_pad);
    if mac {
        // A Mac window names the app in the menu bar, not in its toolbar.
        if !mac_sidebar {
            leading_content = leading_content.child(mac_sidebar_toggle(s, t)).child(el().w(6.0));
        }
    } else {
        // Keep the full wordmark out of the way of long names and window controls.
        let logo = if compact || chrome.leading > 0.0 {
            row().w(if chrome.leading > 0.0 { 36.0 } else { RAIL_WIDTH })
                .center()
                .child(icon(&brand::MARK, 34.0).color(p.accent))
        } else {
            row().pl(18.0).pr(14.0).center_y()
                .child(text("Comfy").font(Type::LOGO).color(p.accent))
                .child(icon(&brand::MARK, 23.0).color(p.accent).mb(9.0))
        };
        leading_content = leading_content.child(logo.a11y_hidden());
    }
    // In Create the composer's workflow chip already names and switches the workflow,
    // so the path carries it only on the other pages and in the graph.
    let project_name = s.project().map_or("Main", |p| p.name.as_str());
    leading_content = leading_content.child(
        row()
            .key("project-pill")
            .h(28.)
            .px(8.)
            .gap(6.)
            .center_y()
            .radius(8.)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Switch project")
            .help("Project: each keeps its own pictures")
            .focus_ring(2., 2., p.accent_text)
            .on_press(|s: &mut StudioApp| {
                s.project_open = !s.project_open;
                s.sidebar.set_open(false)
            })
            .child(icon(&icons::FOLDER, 14.).color(p.faint))
            .child(
                text(project_name.to_string())
                    .font(Type::LABEL)
                    // The parent in the path steps back when the workflow follows it.
                    .color(if creating { p.ink } else { p.muted })
                    .max_w(if compact { 110. } else { 180. })
                    .truncate(),
            )
            .child(icon(&icons::CHEVRON_DOWN, 11.).color(p.faint)),
    );
    if s.project_open {
        let mut menu = col()
            .key("project-popover")
            .w(320.)
            .radius(12.)
            .padding(8.)
            .gap(4.)
            .child(ui::section_label(
                &format!("Projects   {}", s.projects.len()),
                t,
            ));
        for project in &s.projects {
            let id = project.id.clone();
            let rename = id.clone();
            let active = id == s.active_project;
            let indices = s.project_indices(&id, false);
            let newest = indices.first().map(|i| &s.results[*i]);
            let thumb = newest.map_or_else(
                || el().fill(p.well),
                |r| crate::compare::media(s, r, t, rune::SurfaceFit::Fill),
            );
            let count = indices.len();
            let mut item = row()
                .key(format!("project-row-{id}"))
                .h(44.)
                .w_full()
                .px(8.)
                .gap(8.)
                .center_y()
                .radius(6.)
                .hover(p.hover)
                .role("button")
                .label(project.name.clone())
                .on_press(move |s: &mut StudioApp| s.switch_project(&id))
                .child(thumb.size(32., 32.).clip_rounded(6.))
                .child(
                    col()
                        .child(text(project.name.clone()).font(Type::LABEL).color(p.ink))
                        .child(
                            text(format!("{count} takes"))
                                .font(Type::SMALL)
                                .color(p.muted),
                        ),
                )
                .child(spacer());
            if active {
                item = item.child(icon(&icons::CHECK, 14.).color(p.ink));
                if project.id != "default" {
                    let name = project.name.clone();
                    item = item.child(ui::icon_button(
                        &icons::EDIT,
                        "Rename project",
                        false,
                        false,
                        t,
                        move |s: &mut StudioApp| {
                            s.project_rename = Some(rename.clone());
                            s.project_edit.replace_text(&name)
                        },
                    ))
                }
            }
            menu = menu.child(item);
        }
        if s.project_rename.is_some() {
            menu = menu
                .child(
                    rune::text_input(&s.project_edit, Type::LABEL)
                        .key("project-name")
                        .color(p.ink)
                        .on_edit(|s: &mut StudioApp| &mut s.project_edit)
                        .on_input_key(|s: &mut StudioApp, e, _| {
                            if e.key == rune::Key::Enter {
                                s.rename_project();
                                true
                            } else {
                                false
                            }
                        }),
                )
                .child(ui::button(
                    "Save name",
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    false,
                    t,
                    StudioApp::rename_project,
                ))
        }
        menu = menu.child(
            ui::button(
                "New project",
                ButtonVariant::Ghost,
                ButtonSize::Md,
                false,
                t,
                StudioApp::new_project,
            )
            .key("project-new"),
        );
        layer.push(scrim("project-scrim", |s: &mut StudioApp| {
            s.project_open = false;
            s.project_rename = None
        }));
        layer.push(t.floating(menu).anchored(
            "project-pill",
            rune::Side::Bottom,
            rune::Align::Start,
            6.,
        ));
    }

    // The current workflow opens the switcher. A brass dot flags unsaved edits.
    let wf_name = s
        .active_workflow()
        .map(|w| s.preset_name(w))
        .unwrap_or_else(|| "No workflow".to_string());
    let dirty = s.active_workflow().is_some_and(|w| s.unsaved(w));
    let wf_button = row()
        .key("sidebar-toggle")
        .role("button")
        .label("Workflows")
        .help(format!("Open the workflow switcher ({})", crate::shortcuts::format_chord("mod+b")))
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, p.accent_text)
        .on_press(|s: &mut StudioApp| s.sidebar.toggle())
        .child(
            text(wf_name)
                .font(Type::LABEL)
                .color(p.ink)
                .truncate()
                .max_w(if compact { 150.0 } else { 260.0 }),
        );
    let wf_button = if dirty {
        wf_button.child(el().size(6.0, 6.0).radius(3.0).fill(p.warn).label("Unsaved changes"))
    } else {
        wf_button
    }
    .child(icon(&icons::CHEVRON_DOWN, 11.0).color(p.faint));

    let mode_switch = (s.page == Page::Studio).then(|| build_mode_switch(s, t));

    // Two groups: the page's own view tools, then the status, a wider step apart.
    let mut view_tools = row().h_full().center_y().gap(4.0);
    if creating {
        view_tools = view_tools.child(build_view_switch(s, t, compact)).child(
            ui::icon_button(
                if s.feed_favorites {
                    &icons::STAR
                } else {
                    &icons::STAR_OFF
                },
                if s.feed_favorites {
                    "Show every take"
                } else {
                    "Show favorites only"
                },
                s.feed_favorites,
                false,
                t,
                |s: &mut StudioApp| s.feed_favorites = !s.feed_favorites,
            )
            .key("feed-favorites"),
        );
    }
    let mut trailing_content = row()
        .h_full()
        .center_y()
        .justify_end()
        .gap(14.0)
        .pr(trail_pad);
    if creating {
        trailing_content = trailing_content.child(view_tools);
    }
    trailing_content = trailing_content.child(build_activity_capsule(s, t, layer));
    // Windows full screen is borderless with the title strip still drawn: the
    // three caption buttons give way to this one exit button (brief 7).
    if is_full_screen && !mac {
        trailing_content = trailing_content.child(
            ui::icon_button(
                &icons::MINIMIZE,
                &crate::shortcuts::full_screen_label("Exit"),
                false,
                false,
                t,
                |_: &mut StudioApp| {},
            )
            .key("window-exit-full-screen")
            .on_press(|_: &mut StudioApp, tx: &mut rune::Tx| tx.toggle_full_screen()),
        );
    }

    let mut leading = row()
        .key("topbar-leading")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center_y()
        .child(leading_content);
    if !creating {
        leading = leading
            .child(text("/").font(Type::LABEL).color(p.faint).px(2.0))
            .child(wf_button);
    }
    // Equal flex shares centre the tabs until the tools and caption inset need more
    // room. Keep the trailing row's intrinsic minimum so it pushes the tabs left.
    let mut trailing = row().key("topbar-trailing").h_full().center_y().justify_end().child(trailing_content);
    let mut centre = el().key("topbar-centre");
    if let Some(tabs) = mode_switch {
        if compact {
            leading = leading.child(el().w(12.0)).child(tabs);
        } else {
            centre = tabs.ml(12.0).mr(12.0);
        }
    }
    if !compact {
        trailing = trailing.grow(1.0);
    }

    row()
        .key("topbar")
        .instant_changes()
        .window_drag()
        .w_full()
        .h(titlebar_height())
        .center_y()
        .fill(p.chrome)
        .border_sides([0., 0., 1., 0.], p.line)
        .child(leading)
        .child(centre)
        .child(trailing)
}

/// Compare or Single, in Create: the one switch between the two views, in both of them.
/// Labelled while the title strip has room, two icons with tooltips when it is tight; the
/// chosen one raised.
fn build_view_switch(s: &StudioApp, t: &StudioTheme, compact: bool) -> El {
    let p = &t.p;
    let keys = crate::shortcuts::format_chord("mod+shift+g");
    let mut well = row()
        .key("create-view-switch")
        .role("group")
        .label("Create view")
        .h(28.)
        .padding(2.)
        .gap(2.)
        .center_y()
        .radius(8.)
        .fill(if t.dark { p.well } else { p.press });
    for (single, glyph, key, name, tip) in [
        (false, &icons::COMPARE, "create-view-feed", "Compare", "Compare, each workflow's newest take"),
        (true, &icons::IMAGE, "create-view-single", "Single", "Single, one large picture following each new one"),
    ] {
        let on = s.single_view == single;
        let shadow = if on { t.small_shadow() } else { Default::default() };
        let mut segment = row().key(key).role("radio").label(tip).h(24.).gap(6.);
        segment = if compact { segment.w(30.) } else { segment.px(10.) };
        let mut face = row().child(icon(glyph, 14.).color(if on { p.accent_text } else { p.muted }));
        if !compact {
            face = face.gap(6.).center_y().child(
                text(name).font(Type::LABEL).color(if on { p.accent_text } else { p.muted }),
            );
        }
        well = well.child(
            segment
                .checked(on)
                .help(format!("{tip}  {keys}"))
                .center()
                .radius(6.)
                .fill(if on { p.accent_bg } else { Color::TRANSPARENT })
                .box_shadow(shadow)
                .hover(if on { p.accent_bg } else { p.hover })
                .cursor(Cursor::Pointer)
                .focus_ring(2., 2., p.accent_text)
                .on_press(move |s: &mut StudioApp| s.single_view = single)
                .child(face),
        );
    }
    well
}

/// Create or Graph, Studio page only: two quiet tabs rather than a second segmented well,
/// so the Compare and Single switch stays the strip's one control of that shape. The
/// current tab has an accent underline.
fn build_mode_switch(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;
    let graph = s.workspace_mode == WorkspaceMode::Graph;
    let mut tabs = row()
        .key("workspace-mode-switch")
        .role("segmented")
        .label("Workspace")
        .h(titlebar_height())
        .gap(2.)
        .center_y();
    for (i, label, glyph, help) in [
        (0usize, "Create", &icons::CREATE, "Create, the prompt and its controls"),
        (1, "Graph", &icons::GRAPH, "Graph, the workflow's nodes"),
    ] {
        let on = usize::from(graph) == i;
        let fg = if on { p.accent_text } else { p.muted };
        tabs = tabs.child(
            row()
                .key(format!("segment-{label}"))
                .role("segment")
                .label(label)
                .help(help)
                .checked(on)
                .focus_selected(on)
                .h(titlebar_height())
                .px(12.)
                .gap(6.)
                .center()
                .border_sides([0., 0., 3., 0.], if on { p.accent } else { Color::TRANSPARENT })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .focus_ring(2., 2., p.accent_text)
                .on_press(move |s: &mut StudioApp| {
                    if i == 0 {
                        s.leave_graph_mode();
                    } else {
                        s.enter_graph_mode();
                    }
                })
                .child(icon(glyph, 16.).color(fg))
                .child(text(label).font(Type::BODY).color(fg)),
        );
    }
    tabs
}

/// The labelled rail. The active page sits on an accent pill
/// that glides to whichever page you pick, with a lit bar on its leading edge.
pub fn build_rail(s: &StudioApp, t: &StudioTheme) -> El {
    let pages: [(Page, &str, &rune::Icon); 5] = [
        (Page::Studio, "Create", &icons::CREATE),
        (Page::Gallery, "Gallery", &icons::GALLERY),
        (Page::Workflows, "Workflows", &icons::WORKFLOWS),
        (Page::Manager, "Models", &icons::MODELS),
        (Page::Server, "Server", &crate::icons::MONITOR),
    ];

    // Every page is named under its icon, so the rail never has to open over the page
    // to say what it holds.
    let mut items = col().w_full().pt(10.0).px(6.0).gap(6.0);
    for (page, label, glyph) in pages {
        items = items.child(rail_button(glyph, label, s.page == page, true, t, move |s: &mut StudioApp| {
            s.page = page
        }));
    }

    items = items
        .child(spacer())
        .child(
            rail_button(&icons::SEARCH, "Search", s.palette_open, false, t, |s: &mut StudioApp| {
                s.palette_open = true
            })
            .key("toolbar-palette"),
        )
        .child(
            rail_button(
                if t.dark { &icons::SUN } else { &icons::MOON },
                if t.dark { "Light mode" } else { "Dark mode" },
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
            rail_button(&icons::SETTINGS, "Settings", s.settings_open, false, t, |s: &mut StudioApp| {
                s.settings_open = true
            })
            .key("toolbar-settings"),
        )
        .child(el().h(10.0));

    el().key("rail")
        .w(RAIL_WIDTH)
        .fill(t.p.chrome)
        .h_full()
        .min_h(0.0)
        .child(items.key("rail-panel").w_full().h_full().min_h(0.0))
}

/// One rail entry: the icon, and under it the page's name when `named`. Utility
/// buttons keep to the icon and say their name on hover.
fn rail_button(
    glyph: &'static rune::Icon,
    label: &'static str,
    active: bool,
    named: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut StudioApp) + 'static,
) -> El {
    let p = &t.p;
    let fg = if active { p.accent_text } else { p.muted };
    let mut item = col()
        .key(format!("top-tab-{label}"))
        .role("button")
        .label(label)
        .w_full()
        .h(if named { 52.0 } else { 38.0 })
        .gap(3.0)
        .center()
        .radius(12.0)
        .cursor(Cursor::Pointer)
        .hover(if active { Color::TRANSPARENT } else { p.ink.alpha(0.06) })
        .press_scale(0.96)
        .focus_ring(2.0, 2.0, p.accent_text)
        .on_press(on_press);
    if !named {
        item = item.help(label.to_string());
    }
    if active {
        // The pill and its bar are matched across pages, so picking another page
        // slides them there instead of blinking.
        item = item
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(12.0)
                    .fill(p.accent_bg)
                    .border(1.0, p.accent.alpha(0.18))
                    .matched("rail-active-pill"),
            )
            .child(
                el().absolute(-6.0, 16.0)
                    .size(3.0, 20.0)
                    .radius(2.0)
                    .fill(p.accent)
                    .box_shadow(rune::Shadow {
                        x: 0.0,
                        y: 0.0,
                        blur: 10.0,
                        spread: 0.0,
                        color: p.accent.alpha(0.7),
                        inset: false,
                    })
                    .matched("rail-active-bar"),
            );
    }
    item = item.child(icon(glyph, 21.0).color(fg));
    if named {
        item = item.child(
            text(label)
                .font(Type::NUM_SM)
                .color(if active { p.ink } else { p.muted }),
        );
    }
    item
}

/// The workflow switcher: the old sidebar content as a floating panel anchored under the
/// title-strip workflow button. Esc, an outside press or a pick closes it.
pub fn build_sidebar_overlay(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    if !s.sidebar.is_open() {
        return None;
    }
    let panel = t
        .floating(
            build_sidebar(s, t)
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD),
        )
        .anchored(
            if s.page == Page::Studio && s.workspace_mode == WorkspaceMode::App {
                "project-pill"
            } else {
                "sidebar-toggle"
            },
            rune::Side::Bottom,
            if s.page == Page::Studio && s.workspace_mode == WorkspaceMode::App {
                rune::Align::Start
            } else {
                rune::Align::Center
            },
            6.0,
        );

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

    let mut wf_list = col().key("workflow-tabs-bar").w_full().px(8.0).gap(2.0);
    let many_tabs = s.workflows.len() > 1;
    for wf in &s.workflows {
        if !wf
            .name
            .to_lowercase()
            .contains(&s.workflow_search.text.trim().to_lowercase())
        {
            continue;
        }
        let id = wf.id.clone();
        let selected = s.active_workflow_id == wf.id && s.page == Page::Studio;
        let dirty = s.unsaved(wf);
        let source_label = wf.source.label();
        let name_for_rename = wf.name.clone();
        let id_for_rename = id.clone();
        let id_for_close = id.clone();
        let shown_name = s.preset_name(wf);

        let mut wf_row = row()
            .key(format!("sb-wf-{}", wf.id))
            .role("button")
            .label(shown_name.clone())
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
                s.pick_workflow(&id);
                s.page = Page::Studio;
                s.sidebar.set_open(false);
            })
            .pl(8.)
            .child(icon(&icons::WORKFLOWS, 14.0).color(if selected { p.ink } else { p.muted }))
            .child(
                text(shown_name)
                    .font(Type::LABEL)
                    .color(if selected { p.ink } else { p.muted })
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );

        for a in s.allowed_actions(wf) {
            let (fg, bg) = t.tint(a);
            wf_row = wf_row.child(
                row()
                    .h(20.)
                    .px(6.)
                    .radius(6.)
                    .center_y()
                    .fill(bg)
                    .child(text(a.label()).font(Type::SMALL).color(fg)),
            )
        }
        if dirty {
            wf_row = wf_row.child(el().size(6.0, 6.0).radius(3.0).fill(p.warn));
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
                        .child(icon(&crate::icons::PENCIL, 11.0).color(p.muted)),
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
                        .child(icon(&crate::icons::CLOSE, 10.0).color(p.muted))
                } else {
                    el().size(0.0, 0.0)
                });
        } else {
            wf_row = wf_row.child(
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(6.0)
                    .fill(p.raised)
                    .border(1.0, p.line)
                    .child(text(source_label).font(Type::SMALL).color(p.faint)),
            );
        }

        wf_list = wf_list.child(wf_row);
    }

    let scroll_body = col()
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
        .fill(p.raised)
        .child(wf_header)
        .child(
            rune_kit::TextInput::new(&s.workflow_search)
                .placeholder("Search workflows")
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .build(&t.kit)
                .key("workflow-switcher-search"),
        )
        .child(scroll_body)
        .child(server_card(s, t))
}

/// The server status row at the foot of the switcher: connection dot, profile name and a
/// Start button when the service can be launched.
fn server_card(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;

    let conn_dot_color = if s.demo_mode {
        p.warn
    } else {
        match s.connection {
            ConnectionState::Connected => p.ok,
            ConnectionState::Connecting => p.accent_text,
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

    let can_start_service = s.can_start_service();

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
        .fill(p.raised)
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

/// The server status at the trailing end of the title strip. While all is well it is
/// one quiet chip glyph with the card and its memory in the tooltip; in the demo
/// workspace it says "Demo" in muted type. Anything to act on gets words: the step count
/// and a thin bar while a run goes, "Offline" with Connect, "Failed", "Stopped" and
/// "Starting". No coloured dot in any state. Pressing it opens the queue popover.
fn build_activity_capsule(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let p = &t.p;
    let k = &t.kit;
    let offline = !s.demo_mode && s.connection == ConnectionState::Disconnected;
    let starting = s.is_starting();
    let can_start = s.can_start_service();
    let live = matches!(&s.run_phase, ActiveRunPhase::Running { .. });
    let failed = matches!(&s.run_phase, ActiveRunPhase::Failed { .. });

    // What the strip says, and in which colour. Empty while all is well.
    let (status_label, label_color) = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => (format!("{step} / {max_steps}"), p.ink),
        _ if starting => ("Starting".to_string(), p.muted),
        _ if offline => ("Offline".to_string(), p.danger),
        ActiveRunPhase::Failed { .. } => ("Failed".to_string(), p.danger),
        ActiveRunPhase::Stopped => ("Stopped".to_string(), p.muted),
        _ if s.demo_mode => ("Demo".to_string(), p.muted),
        _ => (String::new(), p.muted),
    };
    let done = match &s.run_phase {
        ActiveRunPhase::Done { duration_secs } => Some(format!("Finished in {duration_secs:.1} s")),
        _ => None,
    };

    let gpu = s
        .stats
        .as_ref()
        .and_then(|stats| stats.devices.first())
        .map(|d| {
            let name = device_name(&d.name);
            let gib = (1u64 << 30) as f64;
            let used = d.vram_total.saturating_sub(d.vram_free);
            (
                name.to_string(),
                format!(
                    "{:.1} / {:.0} GB",
                    used as f64 / gib,
                    d.vram_total as f64 / gib
                ),
                used as f32 / d.vram_total.max(1) as f32,
            )
        });
    let help = if s.demo_mode && !live {
        "Demo workspace: simulated runs, no server. Queue".to_string()
    } else if !status_label.is_empty() {
        format!("{status_label}. Server and queue")
    } else if let Some(done) = &done {
        format!("{done}. Server and queue")
    } else if let Some((name, vram, _)) = &gpu {
        format!("{name} · {vram}")
    } else {
        "Server and queue".into()
    };
    let quiet = status_label.is_empty();
    let mut trigger_inner = row()
        .key("activity-capsule")
        .role("button")
        .label("Execution activity and queue")
        .help(help)
        .h(28.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, p.accent_text)
        .on_press(|s: &mut StudioApp| {
            s.queue_popover_open = !s.queue_popover_open;
            if s.queue_popover_open {
                s.refresh_stats()
            }
        });
    trigger_inner = if quiet {
        // All is well: a square icon button, the same size as its neighbours.
        trigger_inner.w(28.0).center().child(icon(&icons::CHIP, 15.0).color(p.muted))
    } else {
        let mut inner = trigger_inner.px(8.0);
        if failed || offline {
            inner = inner.child(icon(&icons::ALERT, 13.0).color(p.danger));
        }
        inner.child(text(status_label).font(Type::NUM).color(label_color))
    };

    if let ActiveRunPhase::Running {
        step, max_steps, ..
    } = s.run_phase
    {
        trigger_inner =
            trigger_inner.child(ui::progress(step as f32 / max_steps.max(1) as f32, 44., t))
    }
    if s.queue.len() > 1 {
        trigger_inner = trigger_inner.child(
            text(format!("+{}", s.queue.len() - 1))
                .font(Type::NUM)
                .color(p.muted)
                .label(format!("{} more queued", s.queue.len() - 1)),
        );
    }

    let mut trigger = trigger_inner;
    if can_start || offline {
        trigger = row().center_y().gap(6.0).child(trigger).child(ui::button(
            s.connect_verb(),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            false,
            t,
            |s: &mut StudioApp| s.connect_action(),
        ));
    }

    let mut pop_body = col().w(300.0).gap(8.0);
    if let Some((name, vram, f)) = gpu {
        pop_body = pop_body.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(text(name).font(Type::LABEL).color(p.ink))
                .child(ui::progress(f, 65., t))
                .child(text(vram).font(Type::NUM).color(p.muted)),
        )
    }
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
            let running = job.running();
            let mut job_row = row()
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(9.0)
                .radius(8.0)
                .fill(if running { p.accent_bg } else { p.raised })
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(if running {
                    p.accent_text
                } else {
                    p.warn
                }))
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
                        .child(icon(&crate::icons::CLOSE, 10.0).color(p.muted)),
                );
            }
            jobs = jobs.child(job_row.border(1.0, p.line));
        }
        pop_body = pop_body.child(
            col().w_full()
                .shrink()
                .min_h(0.0)
                .max_h(280.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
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
        .fill(p.well)
        .clip_rounded(3.0)
        .child(
            el().w_frac(frac.clamp(0.02, 1.0))
                .h_full()
                .radius(3.0)
                .fill(p.accent_text),
        )
        .child(spacer())
}

/// "cuda:0 NVIDIA GeForce RTX 5090 : cudaMallocAsync" reads as "RTX 5090".
pub(crate) fn device_name(raw: &str) -> String {
    let mut name = raw.trim();
    if let Some((head, rest)) = name.split_once(' ')
        && head.contains(':')
        && !head.contains(' ')
    {
        name = rest;
    }
    let name = name.split(" : ").next().unwrap_or(name);
    let name = name.split('(').next().unwrap_or(name);
    let name = name
        .strip_prefix("NVIDIA GeForce ")
        .or_else(|| name.strip_prefix("NVIDIA "))
        .or_else(|| name.strip_prefix("AMD Radeon "))
        .unwrap_or(name);
    name.trim().to_string()
}

/// Width of the Mac sidebar.
pub const MAC_SIDEBAR_WIDTH: f32 = 216.0;

/// The button that shows or hides the Mac sidebar, as every Mac app with a sidebar has
/// beside its traffic lights.
fn mac_sidebar_toggle(s: &StudioApp, t: &StudioTheme) -> El {
    let hidden = s.mac_sidebar_hidden;
    ui::icon_button(
        &rune_kit::shell::SIDEBAR,
        if hidden { "Show sidebar" } else { "Hide sidebar" },
        false,
        false,
        t,
        |s: &mut StudioApp| s.mac_sidebar_hidden = !s.mac_sidebar_hidden,
    )
    .key("mac-sidebar-toggle")
    .help(format!(
        "{} ({})",
        if hidden { "Show sidebar" } else { "Hide sidebar" },
        crate::shortcuts::format_chord("ctrl+mod+s")
    ))
}

/// The Mac window's sidebar: it runs the full height of the window with the traffic
/// lights in its top band, on the app's own canvas, and lists the pages
/// as a Mac source list does: an icon and a name on each row, the current page on a
/// soft rounded highlight. Search, appearance and Settings sit at its foot.
pub fn build_mac_sidebar(s: &StudioApp, t: &StudioTheme) -> El {
    let p = &t.p;
    let pages: [(Page, &str, &rune::Icon); 5] = [
        (Page::Studio, "Create", &icons::CREATE),
        (Page::Gallery, "Gallery", &icons::GALLERY),
        (Page::Workflows, "Workflows", &icons::WORKFLOWS),
        (Page::Manager, "Models", &icons::MODELS),
        (Page::Server, "Server", &crate::icons::MONITOR),
    ];
    let row_for = |key: String, glyph: &'static rune::Icon, label: &'static str, active: bool| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .w_full()
            .h(30.0)
            .px(10.0)
            .gap(9.0)
            .center_y()
            .radius(8.0)
            .cursor(Cursor::Pointer)
            .fill(if active { p.accent_bg } else { Color::TRANSPARENT })
            .border(1.0, if active { p.accent.alpha(0.18) } else { Color::TRANSPARENT })
            .hover(if active { p.accent_bg } else { p.ink.alpha(0.05) })
            .focus_ring(2.0, 1.0, p.accent_text)
            .child(icon(glyph, 16.0).color(if active { p.accent_text } else { p.muted }))
            .child(text(label).font(Type::LABEL).color(p.ink).truncate().grow(1.0))
    };

    let mut list = col().w_full().px(10.0).gap(2.0);
    for (page, label, glyph) in pages {
        list = list.child(
            row_for(format!("top-tab-{label}"), glyph, label, s.page == page)
                .on_press(move |s: &mut StudioApp| s.page = page),
        );
    }

    // The traffic lights take the band's leading end; the band moves the window.
    let header = row()
        .key("mac-sidebar-header")
        .window_drag()
        .w_full()
        .h(titlebar_height())
        .pr(10.0)
        .center_y()
        .justify_end()
        .child(mac_sidebar_toggle(s, t));

    let footer = row()
        .w_full()
        .px(12.0)
        .pb(12.0)
        .gap(2.0)
        .center_y()
        .child(
            ui::icon_button(&icons::SEARCH, "Search", s.palette_open, false, t, |s: &mut StudioApp| {
                s.palette_open = true
            })
            .key("toolbar-palette")
            .help(format!("Search ({})", crate::shortcuts::format_chord("mod+k"))),
        )
        .child(spacer())
        .child(
            ui::icon_button(
                if t.dark { &icons::SUN } else { &icons::MOON },
                if t.dark { "Light mode" } else { "Dark mode" },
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
            ui::icon_button(&icons::SETTINGS, "Settings", s.settings_open, false, t, |s: &mut StudioApp| {
                s.settings_open = true
            })
            .key("toolbar-settings")
            .help(format!("Settings ({})", crate::shortcuts::format_chord("mod+,"))),
        );

    // The sidebar shares the app's canvas, as the rail did, with a hairline between it and
    // the page. Glass is opt-in (`COMFY_STUDIO_GLASS=1`); its material shows only in a
    // see-through window.
    let mut panel = col()
        .key("mac-sidebar")
        .w(MAC_SIDEBAR_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(p.chrome)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(header)
        .child(row().px(18.0).pb(14.0).center_y()
            .child(text("Comfy").font(Type::LOGO).color(p.accent))
            .child(icon(&brand::MARK, 23.0).color(p.accent).mb(9.0)))
        .child(list)
        .child(spacer())
        .child(footer);
    if platform::translucent() {
        panel = panel.system_material(rune::SystemMaterial::Popover);
    }
    panel
}

#[cfg(test)]
mod device_tests {
    #[test]
    fn device_names_read_like_the_card() {
        assert_eq!(
            super::device_name("cuda:0 NVIDIA GeForce RTX 5090 : cudaMallocAsync"),
            "RTX 5090"
        );
        assert_eq!(super::device_name("NVIDIA GeForce RTX 4090"), "RTX 4090");
        assert_eq!(super::device_name("mps"), "mps");
    }
}
