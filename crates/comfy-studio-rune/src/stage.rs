use crate::icons;
use crate::state::{ActiveRunPhase, QueuedJob, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use crate::viewer::open_fullscreen_viewer;
use comfy_core::types::ActionKind;
use comfy_core::types::{GenerationResult, Prompt};
use rune::{
    Color, Cursor, El, LoopSpec, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, spacer, text,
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
const FEED_BOTTOM_PAD: f32 = 440.0;

/// The Studio feed: live and queued runs first, then every result newest first, laid
/// out as independent masonry columns on the starfield.
pub fn build_feed(s: &StudioApp, t: &StudioTheme, reduced_motion: bool) -> El {
    let now = s.clock;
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
    for (index, job) in s
        .queue
        .iter()
        .enumerate()
        .filter(|(_, j)| s.job_in_project(j))
    {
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
            items.push(build_queued_tile(s, t, job, index + 1));
        }
    }

    let selected_id = s
        .selected_result_id
        .as_deref()
        .or_else(|| s.feed_results().next().map(|r| r.id.as_str()));
    // The feed mounts the newest results only; the Gallery holds the whole library.
    let available = s.available_actions();
    let total = s.feed_results().len();
    let indices = s.project_indices(&s.active_project, s.feed_favorites);
    let visible = indices.len();
    for i in indices.iter().take(FEED_LIMIT) {
        let res = &s.results[*i];
        items.push(build_result_tile(
            s,
            t,
            res,
            selected_id == Some(res.id.as_str()),
            reduced_motion,
            &available,
        ));
    }
    if visible > FEED_LIMIT {
        let extra = visible - FEED_LIMIT;
        items.push(
            el().key("feed-more")
                .role("button")
                .label(format!("Open {extra} older images in the gallery"))
                .cursor(rune::Cursor::Pointer)
                .w_full()
                .aspect_ratio(1.0)
                .radius(StudioTheme::R_MD)
                .fill(t.p.raised)
                .hover(t.p.raised.mix(t.p.ink, 0.06))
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
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            row()
                .key("feed-filter")
                .w_full()
                .px(24.)
                .h(32.)
                .center_y()
                .gap(4.)
                .children([("All", false), ("Favorites", true)].map(|(name, on)| {
                    ui::button(
                        name,
                        if on == s.feed_favorites {
                            ui::ButtonVariant::Secondary
                        } else {
                            ui::ButtonVariant::Ghost
                        },
                        ui::ButtonSize::Sm,
                        false,
                        t,
                        move |s: &mut StudioApp| s.feed_favorites = on,
                    )
                }))
                .child(spacer())
                .child(
                    text(format!("{total} takes"))
                        .font(Type::SMALL)
                        .color(t.p.faint),
                ),
        )
        .child(masonry_grid("filmstrip", columns, FEED_BOTTOM_PAD, items))
}

/// Lay `items` into independent columns, filling left to right so the newest images
/// sit in the first row. Every column grows to the same width; every tile keeps its
/// own aspect ratio, so heights stay independent.
pub fn masonry_grid(key: &str, columns: usize, bottom_pad: f32, items: Vec<El>) -> El {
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

pub fn build_result_tile(
    s: &StudioApp,
    t: &StudioTheme,
    r: &GenerationResult,
    selected: bool,
    reduced_motion: bool,
    available: &[bool; 5],
) -> El {
    let key = format!("filmstrip-{}", r.prompt_id);
    let build = || result_tile(s, t, r, selected, reduced_motion, available);
    // Players and animated progress can change without a take mutation. Static
    // tiles depend only on their media handle, metadata and the visible controls.
    if r.animated {
        return build().key(key);
    }
    let version = (
        s.takes_revision,
        t.dark,
        selected,
        reduced_motion,
        available,
        s.eligible_source(r),
        s.tray().iter().position(|id| id == &r.id),
        s.favorites.contains(&r.id),
        s.missing_files.contains(&r.id),
        s.result_images.get(&r.id).map(rune::Image::id),
        memo_layout_width("image-well")
            .unwrap_or(DEFAULT_PANE)
            .to_bits(),
    );
    rune::memo(format!("take-tile-{}", r.id), version, build).key(key)
}
fn result_tile(
    s: &StudioApp,
    t: &StudioTheme,
    r: &GenerationResult,
    selected: bool,
    reduced_motion: bool,
    available: &[bool; 5],
) -> El {
    let aspect = recorded_aspect(r).unwrap_or(1.);
    if s.missing_files.contains(&r.id) {
        let id = r.id.clone();
        return col()
            .w_full()
            .aspect_ratio(aspect)
            .center()
            .gap(8.)
            .fill(t.p.well)
            .radius(12.)
            .child(text("File missing").font(Type::LABEL).color(t.p.muted))
            .child(ui::button(
                "Remove from project",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| s.remove_local_take(&id),
            ));
    }
    let width = memo_layout_width("image-well").unwrap_or(DEFAULT_PANE);
    let cols = column_count(width);
    let narrow = (width - 2. * SIDE_PAD - (cols - 1) as f32 * GAP) / (cols as f32) < 320.;
    let mut buttons = row().gap(4.);
    for (a, g, key) in [
        (ActionKind::Vary, &icons::VARY, "tile-vary"),
        (ActionKind::Edit, &icons::EDIT, "tile-edit"),
        (ActionKind::Animate, &icons::ANIMATE, "tile-animate"),
    ] {
        if r.animated {
            continue;
        }
        let id = r.id.clone();
        let disabled = !available[a as usize] || !s.eligible_source(r);
        buttons = buttons.child(with_key(
            ui::media_pill(
                g,
                a.label(),
                narrow,
                disabled,
                t,
                move |s: &mut StudioApp| s.arm_action(a, &id, true),
            ),
            selected,
            key,
        ));
    }
    let id = r.id.clone();
    if !r.prompt.is_empty() {
        buttons = buttons.child(with_key(
            ui::media_pill(
                &icons::RERUN,
                "Rerun",
                narrow,
                false,
                t,
                move |s: &mut StudioApp| s.rerun(&id),
            ),
            selected,
            "tile-rerun",
        ))
    }
    let id = r.id.clone();
    buttons = buttons.child(with_key(
        ui::media_pill(
            &icons::MORE,
            "More",
            true,
            false,
            t,
            move |s: &mut StudioApp| {
                s.select_result(&id);
                s.tile_menu = Some(id.clone())
            },
        ),
        selected,
        "tile-more",
    ));
    let id = r.id.clone();
    let fav = s.favorites.contains(&id);
    let mut top = row().gap(4.).child(with_key(
        ui::media_pill(
            if fav { &icons::STAR } else { &icons::STAR_OFF },
            "Favorite",
            true,
            false,
            t,
            move |s: &mut StudioApp| s.toggle_favorite(&id),
        ),
        selected,
        "tile-favorite",
    ));
    let id = r.id.clone();
    top = top.child(with_key(
        ui::media_pill(
            &icons::COMPARE,
            "Compare",
            true,
            false,
            t,
            move |s: &mut StudioApp| s.toggle_compare(&id),
        ),
        selected,
        "tile-compare",
    ));
    let id = r.id.clone();
    top = top.child(with_key(
        ui::media_pill(
            &icons::EXPAND,
            "Detail",
            true,
            false,
            t,
            |_: &mut StudioApp| {},
        )
        .on_press_tx(move |s: &mut StudioApp, tx| {
            s.select_result(&id);
            open_fullscreen_viewer(s, tx)
        }),
        selected,
        "tile-detail",
    ));
    let overlay = col()
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .padding(10.)
        // The accent outline marks the selection, so the actions show only on hover.
        .group_opacity(0., 1.)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0., Color::TRANSPARENT),
                (0.45, Color::TRANSPARENT),
                (1., t.p.scrim_bottom),
            ],
        )
        .child(row().w_full().justify_end().child(top))
        .child(spacer())
        .child(
            text(r.title.clone())
                .font(Type::LABEL)
                .color(t.p.glass_ink)
                .truncate(),
        )
        .child(
            text(meta_text(r))
                .font(Type::NUM_SM)
                .color(t.p.glass_muted)
                .truncate(),
        )
        .child(with_key(buttons.mt(8.), selected, "image-actions"));
    let mut badges = row().absolute(8., 8.).gap(4.);
    let mut progress = None;
    if r.animated {
        let duration = r.frame_count.unwrap_or(0) as f32 / r.frame_rate.unwrap_or(24.);
        let frame = s
            .players
            .get(&r.id)
            .filter(|p| p.is_playing())
            .map(|p| (p.time() * r.frame_rate.unwrap_or(24.) as f64) as usize + 1)
            .or_else(|| {
                s.demo_group
                    .contains(&r.id)
                    .then(|| s.demo_frame % r.frame_count.unwrap_or(24).max(1) as usize + 1)
            });
        progress = frame.map(|i| i as f32 / r.frame_count.unwrap_or(24).max(1) as f32);
        badges = badges.child(ui::media_badge(
            &frame.map_or_else(
                || format!("▶ {duration:.1} s"),
                |i| format!("{i} / {}", r.frame_count.unwrap_or(0)),
            ),
            None,
            t,
        ))
    }
    if r.action.needs_source() {
        badges = badges.child(ui::media_badge(
            r.action.lineage_label(),
            Some(t.tint(r.action).0),
            t,
        ))
    }
    let mut frame = el()
        .role("button")
        .label(r.title.clone())
        .w_full()
        .aspect_ratio(sane_aspect(aspect))
        .radius(12.)
        .clip_rounded(12.)
        .fill(t.p.well)
        .hover_group()
        .cursor(Cursor::Pointer)
        .child(with_key(
            crate::compare::media(s, r, t, SurfaceFit::Fill)
                .absolute(0., 0.)
                .w_full()
                .h_full(),
            selected,
            "stage-artwork",
        ))
        .child(overlay)
        .child(badges);
    if selected {
        // Inset, because the tile's rounded clip hides an outline drawn outside it.
        frame = frame.child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .radius(12.)
                .border(2., t.p.accent_text)
                .a11y_hidden(),
        )
    }
    if let Some(f) = progress {
        frame = frame.child(
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(3.)
                .fill(t.p.glass.alpha(0.4))
                .child(
                    el().w_frac(f.clamp(0., 1.))
                        .h_full()
                        .fill(t.p.media_progress),
                ),
        )
    }
    if let Some(i) = s.tray().iter().position(|id| id == &r.id) {
        frame = frame.child(crate::compare::tag(t, i).pin(None, Some(42.), Some(8.), None))
    }
    if fav {
        frame = frame.child(
            el().pin(None, Some(8.), Some(8.), None)
                .size(24., 24.)
                .radius(12.)
                .center()
                .fill(t.p.glass)
                .group_opacity(1., 0.)
                .child(icon(&icons::STAR, 14.).color(t.p.media_favorite)),
        )
    }
    let id = r.id.clone();
    let twice = id.clone();
    let hover = id.clone();
    let video = r.media == comfy_core::types::MediaKind::Video;
    if video {
        frame = frame.on_hover_change(move |s: &mut StudioApp, on, _| {
            if !s.viewer_fullscreen && s.compare_view.is_none() {
                s.clip_hover(&hover, on, reduced_motion)
            }
        });
    }
    {
        let visible_id = id.clone();
        frame = frame.on_visible(move |s: &mut StudioApp, on, _| {
            if on {
                s.visible_images.insert(visible_id.clone());
                s.ensure_result_asset_loaded(&visible_id);
                if video && s.players.len() < 4 && s.clip_paths.contains_key(&visible_id) {
                    s.activate_player(&visible_id, false);
                }
            } else {
                s.visible_images.remove(&visible_id);
                if video {
                    s.release_hidden_player(&visible_id);
                }
            }
        });
    }
    frame
        .on_press_tx(move |s: &mut StudioApp, tx: &mut Tx| {
            if s.selected_result_id.as_ref() == Some(&id) {
                open_fullscreen_viewer(s, tx)
            } else {
                s.select_result(&id)
            }
        })
        .on_double_press_tx(move |s: &mut StudioApp, tx| {
            s.select_result(&twice);
            open_fullscreen_viewer(s, tx)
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
    let parent = job.parent.as_ref().and_then(|id| s.take(id));
    let aspect = parent
        .and_then(|r| recorded_aspect(r))
        .unwrap_or_else(|| run_aspect(s));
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
    } else if let Some(parent) = parent {
        el().absolute(0., 0.)
            .w_full()
            .h_full()
            .fill(t.p.well)
            .child(
                crate::compare::media(s, parent, t, SurfaceFit::Fill)
                    .w_full()
                    .h_full()
                    .opacity(0.35),
            )
            .child(
                el().absolute(0., 0.).w_full().h_full().center().child(
                    text(job.action.running_label())
                        .font(Type::LABEL)
                        .color(t.p.glass_ink),
                ),
            )
    } else {
        let mut placeholder = el()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(t.p.raised)
            .linear_gradient(
                std::f32::consts::FRAC_PI_4,
                [
                    (0.0, t.p.raised),
                    (0.35, t.p.raised.mix(t.p.ink, 0.10)),
                    (0.65, t.p.raised.mix(t.p.ink, 0.10)),
                    (1.0, t.p.raised),
                ],
            );
        if !reduced_motion {
            placeholder = placeholder.looping(LoopSpec::opacity(3.6, 0.0, 0.70, 1.0));
        }
        placeholder.center().child(
            text(job.action.running_label())
                .font(Type::LABEL)
                .color(t.p.muted),
        )
    };

    let scan = row()
        .pin(Some(0.), None, Some(0.), Some(0.))
        .w_full()
        .h(3.)
        .fill(t.p.glass.alpha(0.4))
        .child(el().h(3.).grow(frac).fill(t.p.media_progress))
        .child(el().grow(1. - frac));

    let elapsed = if started_at > 0.0 && now > started_at {
        now - started_at
    } else {
        0.0
    };
    let mut pill = row()
        .pin(Some(8.0), Some(8.0), None, None)
        .h(24.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(StudioTheme::R_SM)
        .fill(t.p.glass)
        .child(el().size(6., 6.).radius(3.).fill(t.p.live))
        .child(
            text(if max_steps > 0 {
                format!("{step} / {max_steps}")
            } else {
                "Developing".to_string()
            })
            .font(Type::NUM)
            .color(t.p.glass_ink),
        );
    if elapsed > 0.05 {
        pill = pill.child(
            text(format!("{elapsed:.0}s"))
                .font(Type::NUM)
                .color(t.p.muted),
        );
    }

    // Stops only this run; anything queued behind it still goes.
    let cancel = ui::media_pill(
        &icons::CLOSE,
        "Cancel run",
        true,
        false,
        t,
        StudioApp::stop_current_job,
    )
    .key(format!("live-cancel-{}", job.prompt_id))
    .pin(None, Some(8.), Some(8.), None)
    .group_opacity(0., 1.);

    el().key(format!("filmstrip-{}", job.prompt_id))
        .label(job.workflow_name.clone())
        .w_full()
        .aspect_ratio(aspect)
        .radius(radius)
        .clip_rounded(radius)
        .fill(t.p.raised)
        .hover_group()
        .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
        .child(art)
        .child(scan)
        .child(pill)
        .child(cancel)
}

fn build_queued_tile(s: &StudioApp, t: &StudioTheme, job: &QueuedJob, position: usize) -> El {
    let pid = job.prompt_id.clone();
    let aspect = job
        .parent
        .as_ref()
        .and_then(|id| s.take(id))
        .and_then(|r| recorded_aspect(r))
        .or_else(|| prompt_aspect(&job.prompt))
        .unwrap_or(1.);
    col()
        .hover_group()
        .gap(4.)
        .key(format!("filmstrip-{}", job.prompt_id))
        .label(format!("{} queued", job.workflow_name))
        .w_full()
        .aspect_ratio(aspect)
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(t.p.raised)
        .center()
        .child(text("Queued").font(Type::LABEL).color(t.p.muted))
        .child(
            text(format!("{position} of {}", s.queue.len()))
                .font(Type::NUM)
                .color(t.p.faint),
        )
        .child(
            ui::media_pill(
                &icons::CLOSE,
                "Cancel job",
                true,
                false,
                t,
                move |s: &mut StudioApp| s.cancel_queue_job(&pid),
            )
            .pin(None, Some(8.), Some(8.), None)
            .group_opacity(0., 1.),
        )
}

fn with_key(el: El, keyed: bool, key: &'static str) -> El {
    if keyed { el.key(key) } else { el }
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
        .map(|d| format!("{d:.1} s"))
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
