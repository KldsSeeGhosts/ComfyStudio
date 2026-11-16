use crate::pixel_icons;
use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use comfy_core::workflows::{controls_for, has_unsaved_edits};
use rune::{Color, Cursor, El, ScrollSpec, SurfaceFit, col, el, icon, row, spacer, text};
use rune_kit::TextInput;
use std::sync::atomic::{AtomicU8, Ordering};

/// 0 = ALL, 1 = FAVOURITES, 2 = SAVED, 3 = TEMP
static GALLERY_FILTER: AtomicU8 = AtomicU8::new(0);

fn section_label(title: &str, t: &StudioTheme) -> El {
    row()
        .center_y()
        .gap(8.0)
        .child(el().size(12.0, 2.0).fill(t.p.coral))
        .child(
            text(title.to_ascii_uppercase())
                .font(Type::PX_LABEL)
                .color(t.p.muted),
        )
}

fn px_chip(label: &str, active: bool, t: &StudioTheme) -> El {
    let base = row()
        .center_y()
        .px(10.0)
        .py(5.0)
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .fill(if active { t.p.coral } else { t.p.card })
        .hover(if active { t.p.coral } else { t.p.sea_bg })
        .child(
            text(label.to_ascii_uppercase())
                .font(Type::PX_LABEL)
                .color(if active { t.p.on_coral } else { t.p.ink }),
        );
    if active {
        t.framed(base)
    } else {
        t.outlined(base)
    }
}

fn px_badge(label: impl Into<String>, bg: Color, fg: Color, t: &StudioTheme) -> El {
    t.outlined(
        el().px(7.0)
            .py(2.0)
            .radius(4.0)
            .fill(bg)
            .child(text(label.into()).font(Type::PX).color(fg)),
    )
}

fn px_button(
    label: &str,
    primary: bool,
    icon_glyph: Option<&'static rune::Icon>,
    t: &StudioTheme,
) -> El {
    let mut inner = row()
        .center_y()
        .gap(6.0)
        .px(12.0)
        .py(6.0)
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .fill(if primary { t.p.coral } else { t.p.card })
        .hover(if primary { t.p.coral } else { t.p.sea_bg });
    if let Some(g) = icon_glyph {
        inner = inner.child(
            icon(g, 14.0).color(if primary { t.p.on_coral } else { t.p.ink }),
        );
    }
    inner = inner.child(
        text(label.to_string())
            .font(Type::LABEL)
            .color(if primary { t.p.on_coral } else { t.p.ink }),
    );
    t.framed(inner)
}

pub fn build_gallery_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.gallery_search.text.trim().to_ascii_lowercase();

    let mut active_filter = GALLERY_FILTER.load(Ordering::Relaxed);
    if s.gallery_favorites_only && active_filter == 0 {
        active_filter = 1;
    }

    let filtered: Vec<_> = s
        .results
        .iter()
        .filter(|r| {
            let matches_tab = match active_filter {
                1 => s.favorites.contains(&r.id),
                2 => r.asset.kind != "temp",
                3 => r.asset.kind == "temp",
                _ => true,
            };
            matches_tab
                && (query.is_empty()
                    || r.title.to_ascii_lowercase().contains(&query)
                    || r.workflow.to_ascii_lowercase().contains(&query)
                    || r.asset.filename.to_ascii_lowercase().contains(&query))
        })
        .collect();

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
                .child(px_badge(
                    format!("{} / {} OUTPUTS", filtered.len(), s.results.len()),
                    t.p.card,
                    t.p.muted,
                    t,
                ))
                .child(spacer())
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
                    px_chip("ALL", active_filter == 0, t)
                        .key("gallery-filter-all")
                        .on_press(|s: &mut StudioApp| {
                            GALLERY_FILTER.store(0, Ordering::Relaxed);
                            s.gallery_favorites_only = false;
                        }),
                )
                .child(
                    px_chip("FAVOURITES", active_filter == 1, t)
                        .key("gallery-filter-fav")
                        .on_press(|s: &mut StudioApp| {
                            GALLERY_FILTER.store(1, Ordering::Relaxed);
                            s.gallery_favorites_only = true;
                        }),
                )
                .child(
                    px_chip("SAVED", active_filter == 2, t)
                        .key("gallery-filter-saved")
                        .on_press(|s: &mut StudioApp| {
                            GALLERY_FILTER.store(2, Ordering::Relaxed);
                            s.gallery_favorites_only = false;
                        }),
                )
                .child(
                    px_chip("TEMP", active_filter == 3, t)
                        .key("gallery-filter-temp")
                        .on_press(|s: &mut StudioApp| {
                            GALLERY_FILTER.store(3, Ordering::Relaxed);
                            s.gallery_favorites_only = false;
                        }),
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
                            px_button("Open Studio", true, Some(&pixel_icons::PLAY), t)
                                .on_press(|s: &mut StudioApp| {
                                    s.page = Page::Studio;
                                    s.workspace_mode = WorkspaceMode::App;
                                })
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
                            px_button("Clear filters", false, Some(&pixel_icons::CLOSE), t)
                                .on_press(|s: &mut StudioApp| {
                                    GALLERY_FILTER.store(0, Ordering::Relaxed);
                                    s.gallery_search.replace_text("");
                                    s.gallery_favorites_only = false;
                                })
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
            .child(section_label("OUTPUTS", t));

        for chunk in filtered.chunks(3) {
            let mut r = row().w_full().gap(14.0);
            for res in chunk {
                let rid_open = res.id.clone();
                let rid_fav = res.id.clone();
                let is_fav = s.favorites.contains(&res.id);
                let is_selected = s.selected_result_id.as_deref() == Some(res.id.as_str());
                let is_temp = res.asset.kind == "temp";
                let short_title: String = res.title.chars().take(48).collect();
                let dims = res
                    .dimensions
                    .map(|d| format!("{}x{}", d.width, d.height))
                    .unwrap_or_else(|| "1024x1024".into());
                let dur = res
                    .duration_secs
                    .map(|d| format!(" · {d:.1}S"))
                    .unwrap_or_default();
                let caption = if is_temp {
                    format!("{dims}{dur} · TEMP")
                } else {
                    format!("{dims}{dur}")
                };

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

                let fav_btn = el()
                    .size(28.0, 28.0)
                    .radius(4.0)
                    .center()
                    .fill(if is_fav { t.p.coral_bg } else { t.p.deep })
                    .border(1.0, if is_fav { t.p.brass } else { t.p.frame })
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut StudioApp| {
                        if !s.favorites.remove(&rid_fav) {
                            s.favorites.insert(rid_fav.clone());
                        }
                    })
                    .child(
                        icon(
                            if is_fav {
                                &pixel_icons::STAR
                            } else {
                                &pixel_icons::STAR_OFF
                            },
                            14.0,
                        )
                        .color(if is_fav { t.p.brass } else { t.p.muted }),
                    );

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
                                            .color(t.p.ink),
                                    )
                                    .child(
                                        text(res.workflow.clone())
                                            .font(Type::SMALL)
                                            .color(t.p.muted),
                                    ),
                            )
                            .child(fav_btn),
                    );

                let card = if is_selected {
                    card_inner
                        .border(2.0, t.p.coral)
                        .box_shadow(t.hard_shadow())
                } else {
                    t.outlined(card_inner)
                };
                r = r.child(card);
            }
            for _ in chunk.len()..3 {
                r = r.child(el().grow(1.0));
            }
            grid = grid.child(r);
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
        .child(px_badge(
            format!("{} WORKFLOWS", matched.len()),
            t.p.card,
            t.p.muted,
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
            px_button("New workflow", true, Some(&pixel_icons::PLUS), t)
                .on_press(|s: &mut StudioApp| s.new_workflow_tab())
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
                            px_button("New workflow", true, Some(&pixel_icons::PLUS), t)
                                .on_press(|s: &mut StudioApp| s.new_workflow_tab()),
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
                            px_button("Clear search", false, Some(&pixel_icons::CLOSE), t)
                                .on_press(|s: &mut StudioApp| s.workflow_search.replace_text("")),
                        ),
                ),
            )
    } else {
        let mut list = col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(12.0)
            .child(section_label("LIBRARY", t));

        for wf in matched {
            let controls = controls_for(&wf.prompt, &s.definitions);
            let id_app = wf.id.clone();
            let id_graph = wf.id.clone();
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
                                    .child(px_badge(
                                        source_label,
                                        t.p.sea_bg,
                                        t.p.sea,
                                        t,
                                    ))
                                    .child(px_badge(
                                        format!("{} NODES", wf.prompt.len()),
                                        t.p.deep,
                                        t.p.muted,
                                        t,
                                    ))
                                    .child(if dirty {
                                        px_badge("UNSAVED", t.p.coral_bg, t.p.brass, t)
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
                        px_button("Open", true, Some(&pixel_icons::PLAY), t).on_press(
                            move |s: &mut StudioApp| {
                                s.select_workflow(&id_app);
                                s.workspace_mode = WorkspaceMode::App;
                                s.page = Page::Studio;
                            },
                        ),
                    )
                    .child(
                        px_button("Graph", false, Some(&pixel_icons::BRANCH), t).on_press(
                            move |s: &mut StudioApp| {
                                s.select_workflow(&id_graph);
                                s.workspace_mode = WorkspaceMode::Graph;
                                s.page = Page::Studio;
                            },
                        ),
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
