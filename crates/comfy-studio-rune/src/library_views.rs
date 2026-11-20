use crate::pixel_icons;
use crate::state::{GalleryFilter, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::GenerationResult;
use comfy_core::workflows::{controls_for, has_unsaved_edits};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, col, el, icon, row, spacer, text};
use rune_kit::TextInput;

fn filter_matches(filter: GalleryFilter, s: &StudioApp, res: &GenerationResult) -> bool {
    match filter {
        GalleryFilter::All => true,
        GalleryFilter::Favorites => s.favorites.contains(&res.id),
        GalleryFilter::Saved => res.asset.kind != "temp",
        GalleryFilter::Temp => res.asset.kind == "temp",
    }
}

fn result_meta(res: &GenerationResult) -> String {
    let dims = res
        .dimensions
        .map(|d| format!("{}x{}", d.width, d.height))
        .unwrap_or_else(|| "1024x1024".into());
    let dur = res
        .duration_secs
        .map(|d| format!(" · {d:.1}S"))
        .unwrap_or_default();
    if res.asset.kind == "temp" {
        format!("{dims}{dur} · TEMP")
    } else {
        format!("{dims}{dur}")
    }
}

fn gallery_card(s: &StudioApp, res: &GenerationResult, t: &StudioTheme) -> El {
    let rid_open = res.id.clone();
    let rid_fav = res.id.clone();
    let rid_cmp = res.id.clone();
    let rid_del = res.id.clone();
    let is_fav = s.favorites.contains(&res.id);
    let is_selected = s.selected_result_id.as_deref() == Some(res.id.as_str());
    let in_compare = s.compare_pair.0.as_deref() == Some(res.id.as_str())
        || s.compare_pair.1.as_deref() == Some(res.id.as_str());
    let deletable = s.demo_mode || (s.helper_installed && res.by_studio);
    let short_title: String = res.title.chars().take(48).collect();
    let caption = result_meta(res);

    let mut art = el()
        .w_full()
        .h(210.0)
        .radius(4.0)
        .fill(t.p.deep)
        .border(1.0, t.p.line);
    if let Some(img) = s.result_images.get(&res.id) {
        art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
    }

    // Hover PX caption overlay at bottom of artwork
    let hover_caption = row()
        .w_full()
        .px(8.0)
        .py(5.0)
        .center_y()
        .fill(t.p.deep.alpha(0.90))
        .border_sides([1.0, 0.0, 0.0, 0.0], t.p.frame)
        .group_opacity(0.0, 1.0)
        .child(text(caption).font(Type::PX).color(t.p.ink))
        .child(spacer())
        .child(text("OPEN").font(Type::PX_LABEL).color(t.p.coral));

    let art_box = el()
        .w_full()
        .h(210.0)
        .radius(4.0)
        .clip_rounded(4.0)
        .child(art)
        .child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .child(spacer())
                .child(hover_caption),
        );

    let fav_btn = ui::icon_button(
        if is_fav {
            &pixel_icons::STAR
        } else {
            &pixel_icons::STAR_OFF
        },
        if is_fav { "Unfavorite" } else { "Favorite" },
        is_fav,
        false,
        t,
        move |s: &mut StudioApp| {
            if !s.favorites.remove(&rid_fav) {
                s.favorites.insert(rid_fav.clone());
            }
        },
    );

    let compare_btn = ui::icon_button(
        &pixel_icons::DIFF,
        if in_compare {
            "Remove from compare"
        } else {
            "Add to compare"
        },
        in_compare,
        false,
        t,
        move |s: &mut StudioApp| {
            let rid = rid_cmp.clone();
            if s.compare_pair.0.as_deref() == Some(rid.as_str()) {
                s.compare_pair.0 = s.compare_pair.1.take();
            } else if s.compare_pair.1.as_deref() == Some(rid.as_str()) {
                s.compare_pair.1 = None;
            } else if s.compare_pair.0.is_none() {
                s.compare_pair.0 = Some(rid);
            } else if s.compare_pair.1.is_none() {
                s.compare_pair.1 = Some(rid);
            } else {
                s.compare_pair.1 = Some(rid);
            }
        },
    );

    let delete_btn = if deletable {
        ui::icon_button(
            &pixel_icons::TRASH,
            "Delete image",
            false,
            false,
            t,
            move |s: &mut StudioApp| {
                s.delete_confirm_id = Some(rid_del.clone());
            },
        )
    } else {
        el()
    };

    let card_inner = col()
        .key(format!("gal-card-{}", res.prompt_id))
        .grow(1.0)
        .min_w(0.0)
        .padding(10.0)
        .gap(10.0)
        .radius(6.0)
        .fill(t.p.card)
        .hover(t.p.sea_bg.alpha(0.35))
        .hover_group()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut StudioApp| {
            s.select_result(&rid_open);
            s.ensure_result_asset_loaded(&rid_open.clone());
            s.viewer_fullscreen = true;
        })
        .child(art_box)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(short_title)
                                .font(Type::LABEL)
                                .color(t.p.ink)
                                .truncate(),
                        )
                        .child(
                            text(res.workflow.clone())
                                .font(Type::SMALL)
                                .color(t.p.muted)
                                .truncate(),
                        ),
                )
                .child(fav_btn)
                .child(compare_btn)
                .child(delete_btn),
        );

    if is_selected {
        card_inner.border(2.0, t.p.coral).box_shadow(t.hard_shadow())
    } else {
        t.outlined(card_inner)
    }
}

fn compare_pane(s: &StudioApp, t: &StudioTheme) -> El {
    let pair: Vec<&GenerationResult> = [
        s.compare_pair.0.as_deref(),
        s.compare_pair.1.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|rid| s.results.iter().find(|r| r.id == rid))
    .collect();

    let mut cards = row().w_full().gap(14.0).center_y();
    for res in pair {
        let mut art = el()
            .w_full()
            .h(260.0)
            .radius(4.0)
            .fill(t.p.deep)
            .border(1.0, t.p.line);
        if let Some(img) = s.result_images.get(&res.id) {
            art = art.pixels_fit(img.pixels(), SurfaceFit::Fit);
        }
        let meta = result_meta(res);
        let short_title: String = res.title.chars().take(64).collect();
        cards = cards.child(
            ui::card_surface(
                t,
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .padding(12.0)
                    .gap(8.0)
                    .child(art)
                    .child(text(short_title).font(Type::LABEL).color(t.p.ink))
                    .child(text(res.workflow.clone()).font(Type::SMALL).color(t.p.muted))
                    .child(text(meta).font(Type::PX).color(t.p.faint)),
            ),
        );
    }

    ui::card_surface(
        t,
        col()
            .w_full()
            .padding(14.0)
            .gap(12.0)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(ui::section_label("COMPARE", t))
                    .child(spacer())
                    .child(
                        ui::button(
                            "Close compare",
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            |s: &mut StudioApp| {
                                s.compare_open = false;
                            },
                        )
                        .key("gallery-compare-close"),
                    ),
            )
            .child(cards),
    )
}

pub fn build_gallery_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.gallery_search.text.trim().to_ascii_lowercase();

    let active_filter = if s.gallery_favorites_only && s.gallery_filter == GalleryFilter::All {
        GalleryFilter::Favorites
    } else {
        s.gallery_filter
    };

    let filtered: Vec<_> = s
        .results
        .iter()
        .filter(|r| {
            filter_matches(active_filter, s, r)
                && (query.is_empty()
                    || r.title.to_ascii_lowercase().contains(&query)
                    || r.workflow.to_ascii_lowercase().contains(&query)
                    || r.asset.filename.to_ascii_lowercase().contains(&query))
        })
        .collect();

    let compare_ready = s.compare_pair.0.is_some() && s.compare_pair.1.is_some();

    let page_header = col()
        .key("gallery-filters")
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(14.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(text("Gallery").font(Type::TITLE).color(t.p.ink))
                .child(ui::badge(
                    &format!("{} / {} OUTPUTS", filtered.len(), s.results.len()),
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
                            s.compare_open = true;
                        },
                    )
                    .key("gallery-compare-open")
                } else {
                    el()
                })
                .child(
                    TextInput::new(&s.gallery_search)
                        .leading_icon(&pixel_icons::SEARCH)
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
                .gap(8.0)
                .child(
                    ui::chip("ALL", "", active_filter == GalleryFilter::All, false, false, t, |s: &mut StudioApp| {
                        s.gallery_filter = GalleryFilter::All;
                        s.gallery_favorites_only = false;
                    })
                        .key("gallery-filter-all")
                )
                .child(
                    ui::chip("FAVOURITES", "", active_filter == GalleryFilter::Favorites, false, false, t, |s: &mut StudioApp| {
                        s.gallery_filter = GalleryFilter::Favorites;
                        s.gallery_favorites_only = true;
                    })
                        .key("gallery-filter-fav")
                )
                .child(
                    ui::chip("SAVED", "", active_filter == GalleryFilter::Saved, false, false, t, |s: &mut StudioApp| {
                        s.gallery_filter = GalleryFilter::Saved;
                        s.gallery_favorites_only = false;
                    })
                        .key("gallery-filter-saved")
                )
                .child(
                    ui::chip("TEMP", "", active_filter == GalleryFilter::Temp, false, false, t, |s: &mut StudioApp| {
                        s.gallery_filter = GalleryFilter::Temp;
                        s.gallery_favorites_only = false;
                    })
                        .key("gallery-filter-temp")
                ),
        );

    let body = if s.results.is_empty() {
        col()
            .key("gallery-empty")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                t.framed(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.card)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.deep)
                                    .center()
                                    .child(icon(&pixel_icons::IMAGE, 22.0).color(t.p.sea)),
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
                t.framed(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.card)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.deep)
                                    .center()
                                    .child(icon(&pixel_icons::SEARCH, 22.0).color(t.p.brass)),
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
        let mut grid = col()
            .w_full()
            .max_w(1200.0)
            .padding(24.0)
            .gap(14.0)
            .child(ui::section_label("OUTPUTS", t));

        if s.compare_open && compare_ready {
            grid = grid.child(compare_pane(s, t));
        }

        for chunk in filtered.chunks(3) {
            let mut r = row().w_full().gap(14.0);
            for res in chunk {
                r = r.child(gallery_card(s, res, t));
            }
            for _ in chunk.len()..3 {
                r = r.child(el().grow(1.0));
            }
            grid = grid.child(r);
        }

        if s.results.len() > s.result_images.len() || s.results.len() >= s.asset_fetch_limit {
            grid = grid.child(
                row()
                    .w_full()
                    .center()
                    .child(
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
            .child(grid)
    };

    col()
        .key("gallery-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.panel)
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

    let header = row()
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
        ))
        .child(spacer())
        .child(
            TextInput::new(&s.workflow_search)
                .leading_icon(&pixel_icons::SEARCH)
                .placeholder("Search workflows, recipes, and templates...")
                .width(Some(280.0))
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .build(k)
                .key("workflows-search"),
        )
        .child(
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
                t.framed(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.card)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.deep)
                                    .center()
                                    .child(icon(&pixel_icons::WORKFLOW, 22.0).color(t.p.sea)),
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
                t.framed(
                    col()
                        .max_w(420.0)
                        .padding(28.0)
                        .gap(12.0)
                        .center()
                        .radius(6.0)
                        .fill(t.p.card)
                        .child(
                            t.outlined(
                                el().size(44.0, 44.0)
                                    .radius(4.0)
                                    .fill(t.p.deep)
                                    .center()
                                    .child(icon(&pixel_icons::SEARCH, 22.0).color(t.p.brass)),
                            ),
                        )
                        .child(
                            text("No matching workflows")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(
                            ui::button(
                                "Clear search",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Md,
                                false,
                                t,
                                |s: &mut StudioApp| s.workflow_search.replace_text(""),
                            ),
                        ),
                ),
            )
    } else {
        let mut list = col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(12.0)
            .child(ui::section_label("LIBRARY", t));

        for wf in matched {
            let controls = controls_for(&wf.prompt, &s.definitions);
            let id_app = wf.id.clone();
            let id_graph = wf.id.clone();
            let id_dup = wf.id.clone();
            let id_ren = wf.id.clone();
            let name_ren = wf.name.clone();
            let dirty = has_unsaved_edits(wf);
            let source_label = wf.source.label().to_ascii_uppercase();

            let card = t.framed(
                row()
                    .key(format!("wf-row-{}", wf.id))
                    .w_full()
                    .padding(14.0)
                    .gap(14.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.card)
                    .child(
                        t.outlined(
                            el().size(42.0, 42.0)
                                .radius(4.0)
                                .fill(t.p.deep)
                                .center()
                                .child(icon(&pixel_icons::WORKFLOW, 20.0).color(t.p.sea)),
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
                                    .child(
                                        text(wf.name.clone())
                                            .font(Type::HEADING)
                                            .color(t.p.ink),
                                    )
                                    .child(ui::badge(
                                        &source_label,
                                        ui::BadgeTone::Ok,
                                        t,
                                    ))
                                    .child(ui::badge(
                                        &format!("{} NODES", wf.prompt.len()),
                                        ui::BadgeTone::Neutral,
                                        t,
                                    ))
                                    .child(if dirty {
                                        ui::badge("UNSAVED", ui::BadgeTone::Warn, t)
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
                    .child(
                        ui::button(
                            "Open",
                            ui::ButtonVariant::Primary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                s.select_workflow(&id_app);
                                s.workspace_mode = WorkspaceMode::App;
                                s.page = Page::Studio;
                            },
                        ),
                    )
                    .child(
                        ui::button(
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
                        ),
                    )
                    .child(
                        ui::icon_button(
                            &pixel_icons::COPY,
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
                            &pixel_icons::PENCIL,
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
            list = list.child(card);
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
        .fill(t.p.panel)
        .child(header)
        .child(body)
}
