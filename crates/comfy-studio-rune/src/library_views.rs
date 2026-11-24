use crate::icons;
use crate::stage;
use crate::state::{GalleryFilter, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::GenerationResult;
use rune::{El, ScrollSpec, col, el, icon, memo, row, spacer, text};
use rune_kit::TextInput;

fn gallery_filter(s: &StudioApp) -> GalleryFilter {
    if s.gallery_favorites_only && s.gallery_filter == GalleryFilter::All {
        GalleryFilter::Favorites
    } else {
        s.gallery_filter
    }
}
pub fn gallery_results(s: &StudioApp) -> Vec<&GenerationResult> {
    s.gallery_indices(gallery_filter(s))
        .iter()
        .map(|i| s.results[*i].as_ref())
        .collect()
}

/// The Gallery count: "7 takes" when nothing filters the list, else "3 of 7 takes".
pub fn take_count(shown: usize, total: usize, filtered: bool) -> String {
    let noun = if total == 1 { "take" } else { "takes" };
    if !filtered {
        format!("{total} {noun}")
    } else {
        format!("{shown} of {total} {noun}")
    }
}

/// One Gallery filter tab, in the Studio's neutral Secondary and Ghost button styles.
fn gallery_tab(
    t: &StudioTheme,
    label: &str,
    key: &str,
    active: GalleryFilter,
    filter: GalleryFilter,
) -> El {
    ui::button(
        label,
        if active == filter {
            ui::ButtonVariant::Secondary
        } else {
            ui::ButtonVariant::Ghost
        },
        ui::ButtonSize::Sm,
        false,
        t,
        move |s: &mut StudioApp| {
            s.gallery_filter = filter;
            s.gallery_favorites_only = filter == GalleryFilter::Favorites;
        },
    )
    .key(key.to_string())
}

pub fn build_gallery_page(s: &StudioApp, t: &StudioTheme, reduced_motion: bool) -> El {
    let k = &t.kit;
    let active_filter = gallery_filter(s);
    let filtered = s.gallery_indices(active_filter);

    let compare_ready = s.tray().len() >= 2;

    let page_header = col()
        .key("gallery-filters")
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(text("Gallery").font(Type::TITLE).color(t.p.ink))
                .child(ui::badge(
                    &take_count(
                        filtered.len(),
                        s.results.len(),
                        active_filter != GalleryFilter::All
                            || !s.gallery_search.text.trim().is_empty(),
                    ),
                    ui::BadgeTone::Neutral,
                    t,
                ))
                .child(spacer())
                .child(if compare_ready {
                    ui::button(
                        "Compare",
                        ui::ButtonVariant::Secondary,
                        ui::ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| {
                            crate::compare::open(s);
                        },
                    )
                    .key("gallery-compare-open")
                } else {
                    el()
                })
                .child(
                    TextInput::new(&s.gallery_search)
                        .leading_icon(&icons::SEARCH)
                        .placeholder("Search prompt, workflow, or filename...")
                        .width(Some(280.0))
                        .on_edit(|s: &mut StudioApp| &mut s.gallery_search)
                        .build(k)
                        .key("gallery-search"),
                ),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(4.0)
                .child(gallery_tab(t, "All", "gallery-filter-all", active_filter, GalleryFilter::All))
                .child(gallery_tab(t, "Favorites", "gallery-filter-fav", active_filter, GalleryFilter::Favorites))
                .child(gallery_tab(t, "Saved", "gallery-filter-saved", active_filter, GalleryFilter::Saved))
                .child(gallery_tab(t, "Temp", "gallery-filter-temp", active_filter, GalleryFilter::Temp)),
        );

    let body = if s.results.is_empty() {
        col()
            .key("gallery-empty")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                t.floating(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(StudioTheme::R_MD)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(StudioTheme::R_SM)
                                    .fill(t.p.well)
                                    .center()
                                    .child(icon(&icons::IMAGE, 22.0).color(t.p.ok)),
                            ),
                        )
                        .child(
                            text("No images yet")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(
                            text("Generated outputs and server history will appear here once you run a workflow.")
                                .font(Type::BODY)
                                .color(t.p.muted),
                        )
                        .child(
                            ui::button(
                                "Open Studio",
                                ui::ButtonVariant::Primary,
                                ui::ButtonSize::Md,
                                false,
                                t,
                                |s: &mut StudioApp| {
                                    s.page = Page::Studio;
                                    s.workspace_mode = WorkspaceMode::App;
                                },
                            )
                                .key("gallery-empty-studio-btn"),
                        ),
                ),
            )
    } else if filtered.is_empty() {
        col()
            .key("gallery-no-match")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                t.floating(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(StudioTheme::R_MD)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(StudioTheme::R_SM)
                                    .fill(t.p.well)
                                    .center()
                                    .child(icon(&icons::SEARCH, 22.0).color(t.p.warn)),
                            ),
                        )
                        .child(
                            text("No matching images")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(
                            text("Try clearing your search or switching back to All outputs.")
                                .font(Type::BODY)
                                .color(t.p.muted),
                        )
                        .child(
                            ui::button(
                                "Clear filters",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Md,
                                false,
                                t,
                                |s: &mut StudioApp| {
                                    s.gallery_filter = GalleryFilter::All;
                                    s.gallery_search.replace_text("");
                                    s.gallery_favorites_only = false;
                                },
                            )
                            .key("gallery-clear-filters-btn"),
                        ),
                ),
            )
    } else {
        let width = memo::layout_with("gallery-page", |[_, _, w, _]| w).unwrap_or(1440.0);
        let columns = stage::column_count(width);
        let mut page_body = col().w_full().gap(14.0).pt(16.0);

        let available = s.available_actions();
        let tiles: Vec<El> = filtered
            .iter()
            .take(s.asset_fetch_limit)
            .map(|i| {
                let res = &s.results[*i];
                stage::build_result_tile(
                    s,
                    t,
                    res,
                    s.selected_result_id.as_ref() == Some(&res.id),
                    reduced_motion,
                    &available,
                )
            })
            .collect();
        page_body = page_body.child(stage::masonry_grid("gallery-grid", columns, 28.0, tiles));

        if filtered.len() > s.asset_fetch_limit {
            page_body = page_body.child(
                row().w_full().center().pb(24.0).child(
                    ui::button(
                        "Load more",
                        ui::ButtonVariant::Secondary,
                        ui::ButtonSize::Md,
                        false,
                        t,
                        |s: &mut StudioApp| s.load_more_assets(),
                    )
                    .key("gallery-load-more"),
                ),
            );
        }

        el().key("gallery-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(page_body)
    };

    col()
        .key("gallery-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(page_header)
        .child(body)
}

pub fn build_workflows_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.workflow_search.text.trim().to_ascii_lowercase();

    let matched: Vec<_> = s
        .workflows
        .iter()
        .filter(|wf| query.is_empty() || wf.name.to_ascii_lowercase().contains(&query))
        .collect();

    let server_wf_count = s
        .workflows
        .iter()
        .filter(|w| w.source == comfy_core::types::WorkflowSource::Server)
        .count();

    let mut header = row()
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(text("Workflows").font(Type::TITLE).color(t.p.ink))
        .child(ui::badge(
            &format!("{} WORKFLOWS", matched.len()),
            ui::BadgeTone::Neutral,
            t,
        ));
    if !s.demo_mode && s.connection == comfy_core::types::ConnectionState::Connected {
        header = header.child(ui::badge(
            &format!("{server_wf_count} FROM SERVER"),
            ui::BadgeTone::Ok,
            t,
        ));
    }
    header = header
        .child(spacer())
        .child(
            TextInput::new(&s.workflow_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Search workflows, recipes, and templates...")
                .width(Some(280.0))
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .build(k)
                .key("workflows-search"),
        );
    if !s.demo_mode && s.connection == comfy_core::types::ConnectionState::Connected {
        header = header.child(
            ui::button(
                "Sync",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                false,
                t,
                |s: &mut StudioApp| s.refresh_server_workflows(),
            )
            .key("wf-page-sync"),
        );
    }
    let header = header.child(
        ui::button(
            "New workflow",
            ui::ButtonVariant::Primary,
            ui::ButtonSize::Md,
            false,
            t,
            |s: &mut StudioApp| s.new_workflow_tab(),
        )
        .key("wf-page-new"),
    );

    let body = if s.workflows.is_empty() {
        col()
            .key("workflows-empty")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                t.outlined(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.raised)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.well)
                                    .center()
                                    .child(icon(&icons::WORKFLOWS, 22.0).color(t.p.ok)),
                            ),
                        )
                        .child(
                            text("No workflows yet")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(
                            text("Create a new workflow tab or connect to a ComfyUI server to load saved graphs.")
                                .font(Type::BODY)
                                .color(t.p.muted),
                        )
                        .child(
                            ui::button(
                                "New workflow",
                                ui::ButtonVariant::Primary,
                                ui::ButtonSize::Md,
                                false,
                                t,
                                |s: &mut StudioApp| s.new_workflow_tab(),
                            ),
                        ),
                ),
            )
    } else if matched.is_empty() {
        col()
            .key("workflows-no-match")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                t.outlined(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.raised)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.well)
                                    .center()
                                    .child(icon(&icons::SEARCH, 22.0).color(t.p.warn)),
                            ),
                        )
                        .child(
                            text("No matching workflows")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(ui::button(
                            "Clear search",
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Md,
                            false,
                            t,
                            |s: &mut StudioApp| s.workflow_search.replace_text(""),
                        )),
                ),
            )
    } else {
        let mut list = col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(12.0)
            .child(ui::section_label("Library", t));

        for wf in matched {
            let controls = s.controls(wf);
            let id_app = wf.id.clone();
            let id_graph = wf.id.clone();
            let id_dup = wf.id.clone();
            let id_ren = wf.id.clone();
            let name_ren = wf.name.clone();
            let dirty = s.unsaved(wf);
            let source_label = wf.source.label().to_string();

            let card = t.outlined(
                row()
                    .key(format!("wf-row-{}", wf.id))
                    .w_full()
                    .padding(14.0)
                    .gap(14.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        t.outlined(
                            el().size(42.0, 42.0)
                                .radius(4.0)
                                .fill(t.p.well)
                                .center()
                                .child(icon(&icons::WORKFLOWS, 20.0).color(t.p.ok)),
                        ),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .center_y()
                                    .gap(8.0)
                                    .child(text(wf.name.clone()).font(Type::HEADING).color(t.p.ink))
                                    .child(ui::badge(&source_label, ui::BadgeTone::Ok, t))
                                    .child(ui::badge(
                                        &format!("{} nodes", wf.prompt.len()),
                                        ui::BadgeTone::Neutral,
                                        t,
                                    ))
                                    .child(if dirty {
                                        ui::badge("Unsaved", ui::BadgeTone::Warn, t)
                                    } else {
                                        el()
                                    }),
                            )
                            .child(
                                text(format!(
                                    "{} controls · {}",
                                    controls.len(),
                                    wf.server_file.as_deref().unwrap_or("Local workspace"),
                                ))
                                .font(Type::SMALL)
                                .color(t.p.muted),
                            ),
                    )
                    .child(ui::button(
                        "Open",
                        ui::ButtonVariant::Primary,
                        ui::ButtonSize::Sm,
                        false,
                        t,
                        move |s: &mut StudioApp| {
                            s.pick_workflow(&id_app);
                            s.workspace_mode = WorkspaceMode::App;
                            s.page = Page::Studio;
                        },
                    ))
                    .child(ui::button(
                        "Graph",
                        ui::ButtonVariant::Secondary,
                        ui::ButtonSize::Sm,
                        false,
                        t,
                        move |s: &mut StudioApp| {
                            s.select_workflow(&id_graph);
                            s.workspace_mode = WorkspaceMode::Graph;
                            s.page = Page::Studio;
                        },
                    ))
                    .child(
                        ui::icon_button(
                            &icons::COPY,
                            "Duplicate workflow",
                            false,
                            false,
                            t,
                            move |s: &mut StudioApp| s.duplicate_tab(&id_dup),
                        )
                        .key(format!("wf-dup-{}", wf.id)),
                    )
                    .child(
                        ui::icon_button(
                            &icons::PENCIL,
                            "Rename workflow",
                            false,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                s.rename_tab_id = Some(id_ren.clone());
                                s.rename_tab_input.replace_text(&name_ren);
                            },
                        )
                        .key(format!("wf-ren-{}", wf.id)),
                    ),
            );
            let caps = s.capabilities(wf);
            let supported = s.allowed_actions(wf);
            let mut use_for = row()
                .center_y()
                .gap(6.)
                .child(ui::section_label("Use for", t));
            if let Some(why) = caps.blocked {
                use_for = use_for.child(ui::badge(
                    match why {
                        comfy_core::capabilities::Blocked::NoOutput => "No output",
                        comfy_core::capabilities::Blocked::NeedsMask => "Needs a mask",
                        comfy_core::capabilities::Blocked::NeedsVideoInput => "Needs a video",
                        comfy_core::capabilities::Blocked::NeedsSeveralImages => {
                            "Needs several images"
                        }
                    },
                    ui::BadgeTone::Warn,
                    t,
                ))
            }
            let missing = comfy_core::capabilities::missing_nodes(&wf.prompt, &s.definitions);
            if !missing.is_empty() {
                use_for = use_for.child(
                    ui::badge("Missing nodes", ui::BadgeTone::Warn, t).help(missing.join(", ")),
                )
            }
            for a in comfy_core::types::ActionKind::ALL {
                let key = comfy_core::capabilities::workflow_key(wf);
                let current = supported.clone();
                let selected = current.contains(&a);
                use_for = use_for.child(ui::button(
                    a.label(),
                    if selected {
                        ui::ButtonVariant::Secondary
                    } else {
                        ui::ButtonVariant::Ghost
                    },
                    ui::ButtonSize::Sm,
                    caps.blocked.is_some() || a.needs_source() != caps.source_slot.is_some(),
                    t,
                    move |s: &mut StudioApp| {
                        let mut actions = current.clone();
                        if selected {
                            actions.retain(|b| *b != a)
                        } else {
                            actions.push(a)
                        }
                        s.workflow_actions.insert(key.clone(), actions);
                        s.graph_revision += 1;
                        s.preferences_dirty = true;
                        s.save_settings()
                    },
                ))
            }
            list = list.child(col().gap(6.).child(card).child(use_for));
        }

        el().key("workflows-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
    };

    col()
        .key("workflows-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(header)
        .child(body)
}
