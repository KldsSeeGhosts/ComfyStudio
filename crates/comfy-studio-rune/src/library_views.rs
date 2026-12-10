use crate::icons;
use crate::stage;
use crate::state::{GalleryFilter, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{ActionKind, GenerationResult};
use rune::{Color, Cursor, El, ScrollSpec, col, el, icon, memo, row, spacer, text};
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
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(text("Gallery").font(Type::TITLE).color(t.p.ink))
                .child(
                    text(take_count(
                        filtered.len(),
                        s.results.len(),
                        active_filter != GalleryFilter::All
                            || !s.gallery_search.text.trim().is_empty(),
                    ))
                    .font(Type::SMALL)
                    .color(t.p.muted),
                )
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
                .child(gallery_tab(
                    t,
                    "All",
                    "gallery-filter-all",
                    active_filter,
                    GalleryFilter::All,
                ))
                .child(gallery_tab(
                    t,
                    "Favorites",
                    "gallery-filter-fav",
                    active_filter,
                    GalleryFilter::Favorites,
                ))
                .child(gallery_tab(
                    t,
                    "Saved",
                    "gallery-filter-saved",
                    active_filter,
                    GalleryFilter::Saved,
                ))
                .child(gallery_tab(
                    t,
                    "Temp",
                    "gallery-filter-temp",
                    active_filter,
                    GalleryFilter::Temp,
                )),
        );

    // Empty states are a quiet stack in the middle of the page: a mark, one line and
    // the way forward. No card, so nothing can spill out of one.
    let empty_state = |key: &str, glyph: &'static rune::Icon, title: &str, note: Option<&str>, action: El| {
        let mut stack = col()
            .w_full()
            .max_w(360.0)
            .gap(10.0)
            .center()
            .child(
                el().size(56.0, 56.0)
                    .radius(28.0)
                    .fill(t.p.accent_bg)
                    .border(1.0, t.p.accent.alpha(0.18))
                    .center()
                    .child(icon(glyph, 22.0).color(t.p.accent_text)),
            )
            .child(text(title.to_string()).font(Type::HEADING).color(t.p.ink).pt(4.0));
        if let Some(note) = note {
            stack = stack.child(
                text(note.to_string())
                    .font(Type::BODY)
                    .color(t.p.muted)
                    .align(rune::Align::Center)
                    .wrap(),
            );
        }
        col()
            .key(key.to_string())
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(stack.child(el().h(4.0)).child(action))
    };
    let body = if s.results.is_empty() {
        empty_state(
            "gallery-empty",
            &icons::IMAGE,
            "No images yet",
            None,
            ui::button(
                "Start creating",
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
        )
    } else if filtered.is_empty() {
        empty_state(
            "gallery-no-match",
            &icons::SEARCH,
            "Nothing matches",
            Some("Clear the search or the filter to see everything."),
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
        )
    } else {
        let width = memo::layout_with("gallery-page", |[_, _, w, _]| w).unwrap_or(1440.0);
        let columns = stage::column_count(width);
        let mut page_body = col().w_full().gap(14.0).pt(16.0);

        let available = s.available_actions();
        let tiles: Vec<(El, f32)> = filtered
            .iter()
            .take(s.asset_fetch_limit)
            .map(|i| {
                let res = &s.results[*i];
                let tile = stage::build_result_tile(
                    s,
                    t,
                    res,
                    s.selected_result_id.as_ref() == Some(&res.id),
                    reduced_motion,
                    &available,
                );
                (tile, stage::tile_aspect(res))
            })
            .collect();
        page_body = page_body.child(stage::justified_rows("gallery-grid", width, columns, 28.0, tiles));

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

/// The group a built-in workflow sits in on the Workflows page, from what it does.
fn preset_group(actions: &[ActionKind]) -> usize {
    use ActionKind::*;
    if actions.contains(&Animate) {
        2
    } else if actions.contains(&Upscale) {
        3
    } else if actions.contains(&Create) || actions.contains(&Vary) && !actions.contains(&Edit) {
        0
    } else {
        1
    }
}

/// One line on what a built-in workflow is good for.
fn preset_blurb(id: &str, profile: &str) -> String {
    match id {
        "starter-sdxl" => "Any SDXL checkpoint, all-round pictures".into(),
        "starter-h3-create" => "Sharp 4 MP pictures that follow long prompts".into(),
        "starter-h3-gguf-create" => "H3 Image from a smaller GGUF file".into(),
        "starter-anima-dit" => "Anime and illustration".into(),
        "starter-flux3-create" => "Photoreal pictures and clean text".into(),
        "starter-zimage-create" => "Fast photoreal pictures".into(),
        "starter-krea2-create" => "Expressive pictures in 9 steps".into(),
        "starter-vary" => "New takes on a picture you made".into(),
        "starter-upscale" => "Four times bigger, quick".into(),
        "starter-upscale-refine" => "Bigger, then redrawn for fine detail".into(),
        "starter-seedvr2-upscale" => "Bigger photos with real texture".into(),
        id if id.contains("edit") => "Change a picture by describing it".into(),
        id if id.contains("animate") => "Turn a picture into a short clip".into(),
        _ => profile.into(),
    }
}

/// Width of a workflow card; its picture is 4:3.
const PRESET_CARD_W: f32 = 236.0;

/// One built-in workflow as a picture-led card: what it makes, then its name and one line.
/// The whole card picks it and opens Create; a right-click chooses its picture.
fn preset_card(s: &StudioApp, t: &StudioTheme, w: &comfy_core::types::Workflow, glyph: &'static rune::Icon, blurb: String) -> El {
    use crate::preset_art::{self, Cover};
    let cover = match preset_art::cover(s, w) {
        Cover::Take(r) => {
            let rid = r.id.clone();
            crate::compare::media(s, r, t, rune::SurfaceFit::Fill).on_visible(move |s: &mut StudioApp, on, _| {
                if on {
                    s.ensure_result_asset_loaded(&rid)
                }
            })
        }
        Cover::Drawn(name) => match s.preset_art.get(name) {
            Some(img) => el().fill(t.p.well).pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            None => el().fill(t.p.well).center().child(icon(glyph, 22.0).color(t.p.faint)),
        },
    };
    let picture = el()
        .w_full()
        .aspect_ratio(4.0 / 3.0)
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(t.p.well)
        .child(cover.absolute(0.0, 0.0).w_full().h_full())
        // What kind of workflow it is, small, over the picture's corner.
        .child(
            el().pin(Some(8.0), None, None, Some(8.0))
                .size(26.0, 26.0)
                .radius(8.0)
                .fill(t.p.glass)
                .center()
                .child(icon(glyph, 14.0).color(t.p.glass_ink)),
        );
    let id = w.id.clone();
    let menu_id = w.id.clone();
    col()
        .key(format!("preset-tile-{}", w.id))
        .role("button")
        .label(format!("Use {}", s.preset_name(w)))
        .w(PRESET_CARD_W)
        .padding(6.0)
        .gap(2.0)
        .radius(StudioTheme::R_LG)
        .cursor(Cursor::Pointer)
        .hover(t.p.hover)
        .press_scale(0.98)
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(move |s: &mut StudioApp| {
            s.pick_workflow(&id);
            s.workspace_mode = WorkspaceMode::App;
            s.page = Page::Studio;
        })
        .on_secondary_press(move |s: &mut StudioApp, at: rune::PointerPress, tx: &mut rune::Tx| {
            open_cover_menu(s, &menu_id, at, tx)
        })
        .child(picture)
        .child(
            text(s.preset_name(w))
                .font(Type::LABEL)
                .color(t.p.ink)
                .truncate()
                .pt(8.0)
                .px(4.0),
        )
        .child(text(blurb).font(Type::SMALL).color(t.p.muted).truncate().px(4.0).pb(4.0))
}

/// A workflow card's right-click menu: show its latest take, or the drawn picture.
fn open_cover_menu(s: &mut StudioApp, id: &str, at: rune::PointerPress, tx: &mut rune::Tx) {
    if !rune::popup_menu_supported() {
        return;
    }
    let Some(w) = s.workflows.iter().find(|w| w.id == id) else {
        return;
    };
    let has_takes = s.results.iter().any(|r| r.workflow == w.name);
    let current = s.workflow_covers.get(id).map(String::as_str);
    let menu = rune::PopupMenu::new()
        .item(
            rune::PopupItem::new("latest", "Show latest picture")
                .enabled(has_takes)
                .checked(has_takes && current != Some(crate::preset_art::BUNDLED)),
        )
        .item(rune::PopupItem::new("drawn", "Show built-in picture").checked(!has_takes || current == Some(crate::preset_art::BUNDLED)));
    let id = id.to_string();
    tx.popup_menu(menu, at, move |s: &mut StudioApp, picked, _| {
        match picked {
            Some("latest") => {
                s.workflow_covers.remove(&id);
            }
            Some("drawn") => {
                s.workflow_covers.insert(id, crate::preset_art::BUNDLED.to_string());
            }
            _ => return,
        }
        s.save_settings();
    });
}

/// The ready-made workflows, grouped by what they make, each a tile with one button.
fn preset_tiles(s: &StudioApp, t: &StudioTheme, query: &str) -> El {
    use comfy_core::types::WorkflowSource;
    const GROUPS: [(&str, &rune::Icon); 4] = [
        ("Pictures", &icons::IMAGE),
        ("Edit", &icons::EDIT),
        ("Video", &icons::ANIMATE),
        ("Upscale", &icons::UPSCALE),
    ];
    let mut groups: [Vec<&comfy_core::types::Workflow>; 4] = Default::default();
    for w in s.workflows.iter().filter(|w| w.source == WorkflowSource::Starter) {
        let name = s.preset_name(w);
        if !query.is_empty()
            && !name.to_ascii_lowercase().contains(query)
            && !w.name.to_ascii_lowercase().contains(query)
        {
            continue;
        }
        groups[preset_group(&s.capabilities(w).actions)].push(w);
    }
    let mut out = col().w_full().gap(18.0);
    let mut waiting = Vec::new();
    for (i, (label, glyph)) in GROUPS.into_iter().enumerate() {
        let mut list = std::mem::take(&mut groups[i]);
        list.sort_by_key(|w| comfy_core::workflows::starter_preference(&w.id));
        let mut tiles = row().w_full().gap(16.0).flex_wrap();
        let mut any = false;
        for w in list {
            if let Some(why) = s.workflow_blocker(w) {
                waiting.push((w, label, why));
                continue;
            }
            any = true;
            let profile = comfy_core::models::profile(s.capabilities(w).family).name;
            tiles = tiles.child(preset_card(s, t, w, glyph, preset_blurb(&w.id, profile)));
        }
        if any {
            out = out.child(
                col()
                    .w_full()
                    .gap(8.0)
                    .child(ui::section_label(label, t))
                    .child(tiles),
            );
        }
    }
    // Built-in workflows that need a model or a node first: folded into one quiet line,
    // opened to one line each with what's missing.
    if !waiting.is_empty() {
        let open = s.workflows_setup_open || !query.is_empty();
        let count = waiting.len();
        let mut block = col().w_full().gap(4.0).child(
            row()
                .key("presets-needs-setup")
                .role("button")
                .label("Needs setup")
                .h(28.0)
                .gap(6.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.workflows_setup_open = !s.workflows_setup_open)
                .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 12.0).color(t.p.faint))
                .child(
                    text(if count == 1 {
                        "1 more needs setup".to_string()
                    } else {
                        format!("{count} more need setup")
                    })
                    .font(Type::SMALL)
                    .color(t.p.muted),
                ),
        );
        if open {
            for (w, group, why) in waiting {
                block = block.child(
                    row()
                        .key(format!("preset-blocked-{}", w.id))
                        .w_full()
                        .h(26.0)
                        .pl(18.0)
                        .gap(10.0)
                        .center_y()
                        .child(text(s.preset_name(w)).font(Type::SMALL).color(t.p.muted).w(190.0).truncate())
                        .child(text(group).font(Type::SMALL).color(t.p.faint).w(70.0))
                        .child(text(why).font(Type::SMALL).color(t.p.faint).grow(1.0).min_w(0.0).truncate()),
                );
            }
        }
        out = out.child(block);
    }
    out
}

pub fn build_workflows_page(s: &StudioApp, t: &StudioTheme) -> El {
    use comfy_core::types::WorkflowSource;
    let k = &t.kit;
    let query = s.workflow_search.text.trim().to_ascii_lowercase();

    let mine: Vec<_> = s
        .workflows
        .iter()
        .filter(|wf| wf.source != WorkflowSource::Starter)
        .filter(|wf| query.is_empty() || wf.name.to_ascii_lowercase().contains(&query))
        .collect();

    let mut header = row()
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(text("Workflows").font(Type::TITLE).color(t.p.ink))
        .child(spacer())
        .child(
            TextInput::new(&s.workflow_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Search workflows")
                .width(Some(240.0))
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .build(k)
                .key("workflows-search"),
        );
    if !s.demo_mode && s.connection == comfy_core::types::ConnectionState::Connected {
        header = header.child(
            ui::button(
                if s.workflow_sync_active {
                    "Syncing..."
                } else {
                    "Sync"
                },
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                s.workflow_sync_active,
                t,
                StudioApp::refresh_server_workflows,
            )
            .help("Refresh workflows and recipes from ComfyUI".to_string())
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

    let mut list = col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(14.0)
        .child(preset_tiles(s, t, &query))
        .child(el().h(6.0))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(ui::section_label("Your workflows", t))
                .child(text(format!("{}", mine.len())).font(Type::NUM_SM).color(t.p.faint)),
        );

    if mine.is_empty() {
        list = list.child(
            text(if query.is_empty() {
                "Workflows you import, save or load from the server show up here."
            } else {
                "None of yours match that search."
            })
            .font(Type::SMALL)
            .color(t.p.muted)
            .key(if query.is_empty() { "workflows-empty" } else { "workflows-no-match" }),
        );
    }

    for wf in mine {
        let id_app = wf.id.clone();
        let id_graph = wf.id.clone();
        let id_dup = wf.id.clone();
        let id_ren = wf.id.clone();
        let id_uses = wf.id.clone();
        let name_ren = wf.name.clone();
        let caps = s.capabilities(wf);
        let supported = s.allowed_actions(wf);
        let mut detail = Vec::new();
        if caps.family != comfy_core::capabilities::ModelFamily::Unknown {
            detail.push(comfy_core::models::profile(caps.family).name.to_string());
        }
        detail.push(wf.source.label().to_string());
        if s.unsaved(wf) {
            detail.push("unsaved".into());
        }
        let blocker = s.workflow_blocker(wf);
        let uses = if supported.is_empty() {
            "Not used in Create".to_string()
        } else {
            format!(
                "Used for {}",
                supported.iter().map(|a| a.label().to_lowercase()).collect::<Vec<_>>().join(", ")
            )
        };
        let uses_open = s.workflow_uses_open.as_deref() == Some(wf.id.as_str());

        let card = row()
            .key(format!("wf-row-{}", wf.id))
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(12.0)
            .center_y()
            .radius(StudioTheme::R_MD)
            .fill(t.p.raised)
            .border(1.0, t.p.line)
            .child(
                el().size(36.0, 36.0)
                    .radius(10.0)
                    .fill(t.p.accent_bg)
                    .center()
                    .child(icon(&icons::WORKFLOWS, 17.0).color(t.p.accent_text)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(wf.name.clone()).font(Type::LABEL).color(t.p.ink).truncate())
                    .child(
                        text(match &blocker {
                            Some(why) => why.clone(),
                            None => detail.join(" · "),
                        })
                        .font(Type::SMALL)
                        .color(if blocker.is_some() { t.p.warn } else { t.p.muted })
                        .truncate(),
                    ),
            )
            .child(
                ghost_text_button(t, &uses, uses_open, move |s: &mut StudioApp| {
                    s.workflow_uses_open =
                        (s.workflow_uses_open.as_deref() != Some(id_uses.as_str())).then(|| id_uses.clone())
                })
                .key(format!("wf-uses-{}", wf.id)),
            )
            .child(ui::button(
                "Use",
                ui::ButtonVariant::Primary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| {
                    s.pick_workflow(&id_app);
                    s.leave_graph_mode();
                    s.page = Page::Studio;
                },
            ))
            .child(
                ui::icon_button(&icons::GRAPH, "Edit in graph", false, false, t, move |s: &mut StudioApp| {
                    s.sync_prompt_edits_to_workflow();
                    s.select_workflow(&id_graph);
                    s.enter_graph_mode();
                    s.page = Page::Studio;
                })
                .key(format!("wf-graph-{}", wf.id)),
            )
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
            );

        let mut item = col().w_full().gap(6.0).child(card);
        if uses_open {
            let mut use_for = row().w_full().pl(62.0).center_y().gap(6.0).flex_wrap();
            for a in ActionKind::ALL {
                let key = comfy_core::capabilities::workflow_key(wf);
                let current = supported.clone();
                let selected = current.contains(&a);
                use_for = use_for.child(ui::button(
                    a.label(),
                    if selected { ui::ButtonVariant::Secondary } else { ui::ButtonVariant::Ghost },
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
            item = item.child(use_for);
        }
        list = list.child(item);
    }

    col()
        .key("workflows-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(header)
        .child(
            el().key("workflows-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
}

/// A quiet text button that shows a choice's current state, like "Used for create".
fn ghost_text_button(t: &StudioTheme, label: &str, active: bool, f: impl Fn(&mut StudioApp) + 'static) -> El {
    row()
        .role("button")
        .label(label.to_string())
        .h(28.0)
        .px(10.0)
        .center_y()
        .gap(4.0)
        .radius(14.0)
        .cursor(Cursor::Pointer)
        .fill(if active { t.p.hover } else { Color::TRANSPARENT })
        .hover(t.p.hover)
        .on_press(f)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted))
        .child(icon(if active { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 11.0).color(t.p.faint))
}
