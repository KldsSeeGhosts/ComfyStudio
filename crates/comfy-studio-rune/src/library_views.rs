use crate::icons;
use crate::stage;
use crate::state::{GalleryFilter, Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::GenerationResult;
use rune::{El, col, el, memo, row, spacer, text};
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

/// The selected gallery filter uses the same accent as the current page.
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
            ui::ButtonVariant::Primary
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
    .radius(14.0)
    .checked(active == filter)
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
        .px(stage::SIDE_PAD)
        .pt(16.0)
        .pb(14.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(text("Gallery").font(Type::HERO).color(t.p.ink))
                .child(
                    text(take_count(
                        filtered.len(),
                        s.results.len(),
                        active_filter != GalleryFilter::All
                            || !s.gallery_search.text.trim().is_empty(),
                    ))
                    .font(Type::LABEL)
                    .color(t.p.accent_text),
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
            .child(crate::dither::empty_mark(t, glyph))
            .child(text(title.to_string()).font(Type::TITLE).color(t.p.ink).pt(4.0));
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
            &crate::brand::MARK,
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
        let mut page_body = col().w_full().gap(14.0);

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

        ui::scroll_viewport("gallery-scroll", page_body)
    };

    col()
        .key("gallery-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(crate::dither::canvas(t))
        .child(page_header)
        .child(body)
}

pub use crate::workflows_page::build_workflows_page;
