use crate::pixel_icons;
use crate::state::{ActiveRunPhase, QueuedJob, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use crate::viewer::open_fullscreen_viewer;
use comfy_core::types::{GenerationResult, Prompt};
use comfy_core::workflows::has_image_input;
use rune::{
    Color, Cursor, El, Image, LoopSpec, ScrollSpec, Shadow, SurfaceFit, TextStyle, Tx, col, el,
    icon, row, scene_clock, spacer, text,
};

/// Narrowest feed tile. The column count follows the pane width, so a 920 px pane
/// gets three columns, 1440 gets five and 2560 tops out at eight.
const MIN_TILE: f32 = 252.0;
const GAP: f32 = 12.0;
const SIDE_PAD: f32 = 24.0;
const MAX_COLUMNS: usize = 8;
/// Most result tiles the feed mounts at once.
const FEED_LIMIT: usize = 96;
/// The width the first frame assumes before any element has been laid out.
const DEFAULT_PANE: f32 = 1440.0;
/// Room for the tallest composer (six prompt rows plus the negative field) and its offset.
const FEED_BOTTOM_PAD: f32 = 380.0;

/// A tile that has an image: a decoded result or the developing preview.
pub struct FeedTile<'a> {
    pub aspect: f32,
    pub selected: bool,
    pub favorite: bool,
    pub image: Option<&'a Image>,
    pub artwork_key: Option<&'a str>,
    pub caption: String,
    pub meta: String,
    pub actions: El,
}

/// The Studio feed: live and queued runs first, then every result newest first, laid
/// out as independent masonry columns on the starfield.
pub fn build_feed(s: &StudioApp, t: &StudioTheme, reduced_motion: bool) -> El {
    let now = scene_clock().now;
    let width = memo_layout_width("image-well").unwrap_or(DEFAULT_PANE);
    let columns = column_count(width);

    let live = match &s.run_phase {
        ActiveRunPhase::Running {
            prompt_id,
            step,
            max_steps,
            started_at,
            ..
        } => Some((prompt_id.as_str(), *step, *max_steps, *started_at)),
        _ => None,
    };

    let mut items: Vec<El> = Vec::new();
    for job in &s.queue {
        if let Some((live_id, step, max_steps, started_at)) = live
            && job.prompt_id == live_id
        {
            items.push(build_live_tile(
                s,
                t,
                job,
                step,
                max_steps,
                started_at,
                now,
                reduced_motion,
            ));
        } else {
            items.push(build_queued_tile(t, job));
        }
    }

    let selected_id = s
        .selected_result_id
        .as_deref()
        .or_else(|| s.results.first().map(|r| r.id.as_str()));
    // The feed mounts the newest results only; the Gallery holds the whole library.
    for res in s.results.iter().take(FEED_LIMIT) {
        items.push(build_result_tile(
            s,
            t,
            res,
            selected_id == Some(res.id.as_str()),
        ));
    }
    if s.results.len() > FEED_LIMIT {
        let extra = s.results.len() - FEED_LIMIT;
        items.push(
            el().key("feed-more")
                .role("button")
                .label(format!("Open {extra} older images in the gallery"))
                .cursor(rune::Cursor::Pointer)
                .w_full()
                .aspect_ratio(1.0)
                .radius(StudioTheme::R_MD)
                .fill(t.p.card)
                .hover(t.p.card.mix(t.p.ink, 0.06))
                .center()
                .on_press(|s: &mut StudioApp| s.page = crate::state::Page::Gallery)
                .child(
                    text(format!("{extra} older in gallery"))
                        .font(Type::LABEL)
                        .color(t.p.muted),
                ),
        );
    }

    col()
        .key("image-well")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(masonry_grid(
            "filmstrip",
            columns,
            FEED_BOTTOM_PAD,
            items,
        ))
}

/// Lay `items` into independent columns, filling left to right so the newest images
/// sit in the first row. Every column grows to the same width; every tile keeps its
/// own aspect ratio, so heights stay independent.
pub fn masonry_grid(
    key: &str,
    columns: usize,
    bottom_pad: f32,
    items: Vec<El>,
) -> El {
    let columns = columns.clamp(1, MAX_COLUMNS);
    let mut buckets: Vec<Vec<El>> = (0..columns).map(|_| Vec::new()).collect();
    for (idx, item) in items.into_iter().enumerate() {
        buckets[idx % columns].push(item);
    }

    let mut grid = row()
        .key(key.to_string())
        .w_full()
        .items_start()
        .gap(GAP)
        .px(SIDE_PAD)
        .pt(SIDE_PAD)
        .pb(bottom_pad);
    for bucket in buckets {
        let mut column = col().grow(1.0).min_w(0.0).items_stretch().gap(GAP);
        for item in bucket {
            column = column.child(item);
        }
        grid = grid.child(column);
    }
    grid
}

pub fn column_count(width: f32) -> usize {
    let inner = (width - SIDE_PAD * 2.0).max(MIN_TILE);
    (((inner + GAP) / (MIN_TILE + GAP)).floor() as usize).clamp(1, MAX_COLUMNS)
}

fn memo_layout_width(key: &str) -> Option<f32> {
    rune::memo::layout_with(key, |[_, _, w, _]| w)
}

/// A result tile: the image with radius R_MD, a coral ring when selected, and the prompt
/// and actions as an overlay. The selected tile shows its overlay all the time; the rest
/// fade it in on hover.
pub fn feed_tile(t: &StudioTheme, tile: FeedTile<'_>) -> El {
    let aspect = sane_aspect(tile.aspect);
    let radius = StudioTheme::R_MD;

    let mut art = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(radius)
        .clip_rounded(radius)
        .fill(t.p.deep);
    if let Some(key) = tile.artwork_key {
        art = art.key(key.to_string());
    }
    if let Some(img) = tile.image {
        art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
    }

    let mut caption = col().w_full().px(12.0).pb(12.0).gap(2.0).child(
        text(tile.caption)
            .font(TextStyle::new(13.0, 400.0).lh(18.0))
            .color(t.p.ink)
            .truncate(),
    );
    if !tile.meta.is_empty() {
        caption = caption.child(text(tile.meta).font(Type::SMALL).color(t.p.muted).truncate());
    }

    let overlay = col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, Color::TRANSPARENT),
                (0.48, Color::TRANSPARENT),
                (1.0, t.p.deep.alpha(0.85)),
            ],
        )
        .child(spacer())
        .child(caption)
        .child(
            el()
                .pin(None, Some(10.0), Some(10.0), None)
                .child(tile.actions),
        );

    let overlay = if tile.selected {
        overlay.group_opacity(1.0, 1.0)
    } else {
        overlay.group_opacity(0.0, 1.0)
    };

    let mut frame = el()
        .w_full()
        .aspect_ratio(aspect)
        .radius(radius)
        .clip_rounded(radius)
        .fill(t.p.deep)
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(art)
        .child(overlay);

    if tile.selected {
        frame = frame.box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 2.0,
            color: t.p.coral,
            inset: false,
        });
    }

    if tile.favorite {
        frame = frame.child(
            el()
                .pin(Some(10.0), Some(10.0), None, None)
                .size(22.0, 22.0)
                .radius(11.0)
                .fill(t.p.deep.alpha(0.55))
                .center()
                .a11y_hidden()
                .child(icon(&pixel_icons::STAR, 12.0).color(t.p.brass)),
        );
    }

    frame
}

fn build_result_tile(
    s: &StudioApp,
    t: &StudioTheme,
    res: &GenerationResult,
    selected: bool,
) -> El {
    let img = s.result_images.get(&res.id);
    let aspect = img
        .and_then(|img| img.size())
        .map(|[w, h]| w as f32 / h.max(1) as f32)
        .or_else(|| recorded_aspect(res));
    let is_fav = s.favorites.contains(&res.id);
    let actions = result_actions(s, t, res, selected);
    let rid_press = res.id.clone();
    let rid_double = res.id.clone();
    let caption: String = if res.title.is_empty() {
        res.workflow.clone()
    } else {
        res.title.clone()
    };

    feed_tile(
        t,
        FeedTile {
            aspect: aspect.unwrap_or(1.0),
            selected,
            favorite: is_fav,
            image: img,
            artwork_key: selected.then_some("stage-artwork"),
            caption,
            meta: meta_text(res),
            actions,
        },
    )
    .key(format!("filmstrip-{}", res.prompt_id))
    .role("button")
    .label(res.title.clone())
    .on_press_tx(move |s: &mut StudioApp, tx: &mut Tx| {
        if s.selected_result_id.as_deref() == Some(rid_press.as_str()) {
            open_fullscreen_viewer(s, tx);
        } else {
            s.select_result(&rid_press);
        }
    })
    .on_double_press_tx(move |s: &mut StudioApp, tx: &mut Tx| {
        s.select_result(&rid_double);
        open_fullscreen_viewer(s, tx);
    })
}

fn build_live_tile(
    s: &StudioApp,
    t: &StudioTheme,
    job: &QueuedJob,
    step: u32,
    max_steps: u32,
    started_at: f64,
    now: f64,
    reduced_motion: bool,
) -> El {
    let aspect = run_aspect(s);
    let frac = if max_steps > 0 {
        (step as f32 / max_steps as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let radius = StudioTheme::R_MD;

    let art = if let Some(img) = &s.live_preview_image {
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        let mut placeholder = el()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(t.p.card)
            .linear_gradient(
                std::f32::consts::FRAC_PI_4,
                [
                    (0.0, t.p.card),
                    (0.35, t.p.card.mix(t.p.ink, 0.10)),
                    (0.65, t.p.card.mix(t.p.ink, 0.10)),
                    (1.0, t.p.card),
                ],
            );
        if !reduced_motion {
            placeholder = placeholder.looping(LoopSpec::opacity(3.6, 0.0, 0.70, 1.0));
        }
        placeholder
    };

    let scan = col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        .child(el().w_full().grow(frac.max(0.001)))
        .child(el().w_full().h(1.0).fill(t.p.coral))
        .child(el().w_full().grow((1.0 - frac).max(0.001)));

    let elapsed = if started_at > 0.0 && now > started_at {
        now - started_at
    } else {
        0.0
    };
    let mut pill = row()
        .pin(Some(12.0), None, None, Some(12.0))
        .h(24.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(StudioTheme::R_SM)
        .fill(t.p.deep.alpha(0.66))
        .child(
            text(if max_steps > 0 {
                format!("{step} / {max_steps}")
            } else {
                "Developing".to_string()
            })
            .font(Type::PX)
            .color(t.p.ink),
        );
    if elapsed > 0.05 {
        pill = pill.child(text(format!("{elapsed:.0}s")).font(Type::PX).color(t.p.muted));
    }

    el()
        .key(format!("filmstrip-{}", job.prompt_id))
        .label(job.workflow_name.clone())
        .w_full()
        .aspect_ratio(aspect)
        .radius(radius)
        .clip_rounded(radius)
        .fill(t.p.card)
        .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
        .child(art)
        .child(scan)
        .child(pill)
}

fn build_queued_tile(t: &StudioTheme, job: &QueuedJob) -> El {
    el()
        .key(format!("filmstrip-{}", job.prompt_id))
        .label(format!("{} queued", job.workflow_name))
        .w_full()
        .aspect_ratio(1.0)
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(t.p.card)
        .center()
        .child(text("Queued").font(Type::LABEL).color(t.p.muted))
}

fn with_key(el: El, keyed: bool, key: &'static str) -> El {
    if keyed { el.key(key) } else { el }
}

/// The small ghost action row over a tile. Only the selected tile carries the stable
/// `viewer-*` keys so each appears once in the tree.
fn result_actions(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, keyed: bool) -> El {
    let starred = s.favorites.contains(&r.id);
    let can_input = s
        .active_workflow()
        .map(|wf| has_image_input(&wf.prompt))
        .unwrap_or(false);
    let can_delete = s.can_delete_result(r);

    let star_id = r.id.clone();
    let rid = r.id.clone();
    let mut bar = row()
        .h(32.0)
        .px(4.0)
        .gap(1.0)
        .center_y()
        .radius(StudioTheme::R_SM)
        .fill(t.p.card.alpha(0.86))
        .child(with_key(
            ui::icon_button(
                if starred {
                    &pixel_icons::STAR
                } else {
                    &pixel_icons::STAR_OFF
                },
                if starred { "Unfavorite" } else { "Favorite" },
                starred,
                false,
                t,
                move |s: &mut StudioApp| {
                    if !s.favorites.remove(&star_id) {
                        s.favorites.insert(star_id.clone());
                    }
                },
            ),
            keyed,
            "viewer-favorite",
        ))
        .child(with_key(
            ui::icon_button(&pixel_icons::COMPOSE, "Reuse prompt", false, false, t, {
                let rid = rid.clone();
                move |s: &mut StudioApp| s.reuse_result_prompt(&rid)
            }),
            keyed,
            "viewer-reuse-prompt",
        ))
        .child(with_key(
            ui::icon_button(&pixel_icons::RELOAD, "Reuse all inputs", false, false, t, {
                let rid = rid.clone();
                move |s: &mut StudioApp| s.reuse_result_all(&rid)
            }),
            keyed,
            "viewer-reuse-params",
        ))
        .child(with_key(
            ui::icon_button(&pixel_icons::COPY, "Make variations", false, false, t, {
                let rid = rid.clone();
                move |s: &mut StudioApp| s.generate_variations(&rid)
            }),
            keyed,
            "viewer-variations",
        ));

    if can_input {
        bar = bar.child(with_key(
            ui::icon_button(&pixel_icons::IMAGE, "Use as input image", false, false, t, {
                let rid = rid.clone();
                move |s: &mut StudioApp| s.use_result_as_input(&rid)
            }),
            keyed,
            "viewer-use-as-input",
        ));
    }

    bar = bar.child(
        with_key(
            ui::icon_button(
                &pixel_icons::EXPAND,
                "Open detail view",
                false,
                false,
                t,
                |_: &mut StudioApp| {},
            ),
            keyed,
            "viewer-fullscreen-button",
        )
        .on_press_tx({
            let rid = rid.clone();
            move |s: &mut StudioApp, tx: &mut Tx| {
                // Open the tile that was pressed, not whichever result was selected before.
                s.select_result(&rid);
                open_fullscreen_viewer(s, tx)
            }
        }),
    );

    if can_delete {
        bar = bar.child(with_key(
            ui::icon_button(&pixel_icons::TRASH, "Delete image", false, false, t, {
                let rid = rid.clone();
                move |s: &mut StudioApp| s.delete_confirm_id = Some(rid.clone())
            }),
            keyed,
            "viewer-delete",
        ));
    }

    with_key(bar, keyed, "image-actions")
}

fn recorded_aspect(res: &GenerationResult) -> Option<f32> {
    res.dimensions
        .filter(|d| d.width > 0 && d.height > 0)
        .map(|d| d.width as f32 / d.height as f32)
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.05 && aspect < 20.0 {
        // Panoramas and tall strips are cropped to a tile that still fits its controls.
        aspect.clamp(0.45, 2.4)
    } else {
        1.0
    }
}

fn meta_text(res: &GenerationResult) -> String {
    let dims = res
        .dimensions
        .map(|d| format!("{} \u{00d7} {}", d.width, d.height))
        .unwrap_or_default();
    let dur = res
        .duration_secs
        .map(|d| format!("{d:.1}s"))
        .unwrap_or_default();
    [res.workflow.clone(), dims, dur]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("  \u{00b7}  ")
}

/// The run's own frame: the live preview ratio when there is one, otherwise the size
/// recorded on the active workflow's latent node.
fn run_aspect(s: &StudioApp) -> f32 {
    if let Some(img) = &s.live_preview_image
        && let Some([w, h]) = img.size()
        && w > 0
        && h > 0
    {
        return sane_aspect(w as f32 / h as f32);
    }
    if let Some(wf) = s.active_workflow()
        && let Some(aspect) = prompt_aspect(&wf.prompt)
    {
        return aspect;
    }
    1.0
}

fn prompt_aspect(prompt: &Prompt) -> Option<f32> {
    for node in prompt.values() {
        let w = node.inputs.get("width").and_then(|v| v.as_f64());
        let h = node.inputs.get("height").and_then(|v| v.as_f64());
        if let (Some(w), Some(h)) = (w, h)
            && w > 0.0
            && h > 0.0
        {
            return Some(sane_aspect(w as f32 / h as f32));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::column_count;

    #[test]
    fn feed_columns_follow_the_pane_width() {
        assert_eq!(column_count(300.0), 1);
        assert_eq!(column_count(864.0), 3);
        assert_eq!(column_count(1384.0), 5);
        assert_eq!(column_count(2504.0), 8);
    }
}
