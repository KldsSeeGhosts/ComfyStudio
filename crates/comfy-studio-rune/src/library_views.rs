use crate::icons;
use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::theme::StudioTheme;
use comfy_core::workflows::{controls_for, has_unsaved_edits};
use rune::{El, ScrollSpec, SurfaceFit, col, el, icon, row, spacer, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant,
    Switch, TextInput,
};

pub fn build_gallery_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.gallery_search.text.trim().to_ascii_lowercase();

    let filtered: Vec<_> = s
        .results
        .iter()
        .filter(|r| {
            (!s.gallery_favorites_only || s.favorites.contains(&r.id))
                && (query.is_empty()
                    || r.title.to_ascii_lowercase().contains(&query)
                    || r.workflow.to_ascii_lowercase().contains(&query)
                    || r.asset.filename.to_ascii_lowercase().contains(&query))
        })
        .collect();

    let filter_bar = row()
        .key("gallery-filters")
        .w_full()
        .px(18.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
        .child(
            TextInput::new(&s.gallery_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Search prompt, workflow, or filename…")
                .width(Some(280.0))
                .on_edit(|s: &mut StudioApp| &mut s.gallery_search)
                .build(k)
                .key("gallery-search"),
        )
        .child(
            Switch::new(s.gallery_favorites_only)
                .label("Favorites only")
                .on_toggle(|s: &mut StudioApp| s.gallery_favorites_only = !s.gallery_favorites_only)
                .build(k),
        )
        .child(spacer())
        .child(
            text(format!("{} of {} outputs", filtered.len(), s.results.len()))
                .font(k.ty.small)
                .color(k.c.text_muted),
        );

    let mut grid = col().w_full().padding(18.0).gap(14.0);
    // Chunk into responsive rows of 3 tiles
    for chunk in filtered.chunks(3) {
        let mut r = row().w_full().gap(14.0);
        for res in chunk {
            let rid_open = res.id.clone();
            let rid_fav = res.id.clone();
            let is_fav = s.favorites.contains(&res.id);
            let short_title: String = res.title.chars().take(54).collect();
            let dims = res
                .dimensions
                .map(|d| format!("{}×{}", d.width, d.height))
                .unwrap_or_else(|| "1024×1024".into());

            let mut art = el()
                .w_full()
                .h(200.0)
                .radius(k.radius.md)
                .fill(t.well)
                .border(0.5, t.well_border);
            if let Some(img) = s.result_images.get(&res.id) {
                art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
            }

            let card = col()
                .key(format!("gal-card-{}", res.prompt_id))
                .grow(1.0)
                .min_w(0.0)
                .padding(10.0)
                .gap(8.0)
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .border(0.5, k.c.border_weak)
                .hover(k.c.hover)
                .on_press(move |s: &mut StudioApp| {
                    s.selected_result_id = Some(rid_open.clone());
                    s.page = Page::Studio;
                    s.workspace_mode = WorkspaceMode::App;
                })
                .child(art)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.0)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(short_title)
                                        .font(k.ty.small_medium)
                                        .color(k.c.text_base),
                                )
                                .child(
                                    text(format!("{} · {dims}", res.workflow))
                                        .font(k.ty.small)
                                        .color(k.c.text_faint),
                                ),
                        )
                        .child(
                            IconButton::new(&icons::STAR)
                                .variant(if is_fav {
                                    IconButtonVariant::Contrast
                                } else {
                                    IconButtonVariant::GhostMuted
                                })
                                .control_size(ControlSize::Small)
                                .label("Favorite")
                                .on_press(move |s: &mut StudioApp| {
                                    if !s.favorites.remove(&rid_fav) {
                                        s.favorites.insert(rid_fav.clone());
                                    }
                                })
                                .build(k),
                        ),
                );
            r = r.child(card);
        }
        // Pad remaining columns so cards align evenly
        for _ in chunk.len()..3 {
            r = r.child(el().grow(1.0));
        }
        grid = grid.child(r);
    }

    col()
        .key("gallery-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(filter_bar)
        .child(
            el().key("gallery-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(grid),
        )
}

pub fn build_workflows_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.workflow_search.text.trim().to_ascii_lowercase();

    let header = row()
        .w_full()
        .px(18.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
        .child(
            TextInput::new(&s.workflow_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Search workflows, recipes, and templates…")
                .width(Some(280.0))
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .build(k)
                .key("workflows-search"),
        )
        .child(spacer())
        .child(
            Button::new("+ New Workflow")
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut StudioApp| s.new_workflow_tab())
                .build(k)
                .key("wf-page-new"),
        );

    let mut list = col().w_full().padding(18.0).gap(10.0);
    for wf in &s.workflows {
        if !query.is_empty() && !wf.name.to_ascii_lowercase().contains(&query) {
            continue;
        }
        let controls = controls_for(&wf.prompt, &s.definitions);
        let id_app = wf.id.clone();
        let id_graph = wf.id.clone();
        let dirty = has_unsaved_edits(wf);

        let card = row()
            .key(format!("wf-row-{}", wf.id))
            .w_full()
            .padding(14.0)
            .gap(12.0)
            .center_y()
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(0.5, k.c.border_base)
            .child(
                el().size(38.0, 38.0)
                    .radius(k.radius.md)
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon(&icons::WORKFLOWS, 18.0).color(k.c.text_base)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        row()
                            .center_y()
                            .gap(8.0)
                            .child(text(wf.name.clone()).font(k.ty.body_medium).color(k.c.text_base))
                            .child(Badge::new(wf.source.label()).variant(BadgeVariant::Neutral).build(k))
                            .child(if wf.opens_in_app_mode {
                                Badge::new("App Mode").variant(BadgeVariant::Subtle).build(k)
                            } else {
                                Badge::new("Node Graph").variant(BadgeVariant::Subtle).build(k)
                            }),
                    )
                    .child(
                        text(format!(
                            "{} nodes · {} controls · {}{}",
                            wf.prompt.len(),
                            controls.len(),
                            wf.server_file.as_deref().unwrap_or("Local workspace"),
                            if dirty { " (unsaved edits)" } else { "" }
                        ))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                    ),
            )
            .child(
                Button::new("Open App")
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut StudioApp| {
                        s.select_workflow(&id_app);
                        s.workspace_mode = WorkspaceMode::App;
                        s.page = Page::Studio;
                    })
                    .build(k),
            )
            .child(
                Button::new("Edit Graph")
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut StudioApp| {
                        s.select_workflow(&id_graph);
                        s.workspace_mode = WorkspaceMode::Graph;
                        s.page = Page::Studio;
                    })
                    .build(k),
            );
        list = list.child(card);
    }

    col()
        .key("workflows-page")
        .w_full()
        .h_full()
        .min_h(0.0)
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
