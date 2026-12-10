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
const MIN_TILE: f32 = 236.0;
const GAP: f32 = 8.0;
const SIDE_PAD: f32 = 12.0;
const MAX_COLUMNS: usize = 8;
/// Most result tiles the feed mounts at once.
const FEED_LIMIT: usize = 96;
const TILE_RADIUS: f32 = 10.0;

/// New tiles rise a few points and fade in, the way a print settles on a table.
pub fn tile_entrance() -> rune::Transition {
    rune::Transition::offset(0., 10.)
        .combined(rune::Transition::scale(0.97))
        .combined(rune::Transition::opacity())
}

/// A finished picture comes into focus: it starts soft and a touch large, then
/// settles sharp, so the moment it lands reads as a reveal rather than a swap.
pub fn art_reveal() -> rune::Transition {
    rune::Transition::blur(4.)
        .combined(rune::Transition::scale(1.04))
        .combined(rune::Transition::opacity())
}
/// The width the first frame assumes before any element has been laid out.
const DEFAULT_PANE: f32 = 1440.0;
/// Room for the tallest composer (six prompt rows plus the negative field) and its offset.
const FEED_BOTTOM_PAD: f32 = 440.0;

/// The Studio feed: queued and live runs first, then every result newest first, in rows
/// that read left to right.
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

    // Everything reads newest first, left to right and then down: runs still waiting
    // (the last one queued first), the running one, runs that need a decision (failed,
    // stopped), then finished takes. A take that lands replaces its run's placeholder in
    // the same place.
    let mut items: Vec<(El, f32)> = Vec::new();
    let ours: Vec<(usize, &QueuedJob)> = s
        .queue
        .iter()
        .enumerate()
        .filter(|(_, j)| s.job_in_project(j))
        .collect();
    for &(index, job) in ours.iter().rev() {
        if let Some((live_id, step, max_steps, started_at)) = live
            && job.prompt_id == live_id
        {
            items.push((
                build_live_tile(s, t, job, step, max_steps, started_at, now, reduced_motion),
                live_aspect(s, job),
            ));
        } else {
            items.push((build_queued_tile(s, t, job, index + 1), job_aspect(s, job)));
        }
    }
    for job in s.settled.iter().filter(|j| s.job_in_project(j)) {
        items.push((build_settled_tile(s, t, job), job_aspect(s, job).max(1.0)));
    }

    let selected_id = s
        .selected_result_id
        .as_deref()
        .or_else(|| s.feed_results().next().map(|r| r.id.as_str()));
    // The feed mounts the newest results only; the Gallery holds the whole library.
    let available = s.available_actions();
    let indices = s.project_indices(&s.active_project, s.feed_favorites);
    let visible = indices.len();
    for i in indices.iter().take(FEED_LIMIT) {
        let res = &s.results[*i];
        items.push((
            build_result_tile(
                s,
                t,
                res,
                selected_id == Some(res.id.as_str()),
                reduced_motion,
                &available,
            ),
            tile_aspect(res),
        ));
    }
    if visible > FEED_LIMIT {
        let extra = visible - FEED_LIMIT;
        items.push((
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
            1.0,
        ));
    }

    col()
        .key("image-well")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(justified_rows("filmstrip", width, columns, FEED_BOTTOM_PAD, items))
}

/// Lay `items` (newest first) in rows that read left to right and then down. Each row
/// keeps its pictures' shapes at one shared height and fills the pane's width; the last
/// row stays at the usual height and keeps to the left. `width` is the pane's width,
/// `columns` how many square tiles a row holds, and the aspects are width over height.
pub fn justified_rows(
    key: &str,
    width: f32,
    columns: usize,
    bottom_pad: f32,
    items: Vec<(El, f32)>,
) -> El {
    let inner = (width - SIDE_PAD * 2.0).max(MIN_TILE);
    let aspects: Vec<f32> = items.iter().map(|(_, a)| sane_aspect(*a)).collect();
    let rows = row_breaks(&aspects, inner, columns);
    let mut grid = col()
        .key(key.to_string())
        .w_full()
        .gap(GAP)
        .px(SIDE_PAD)
        .pt(SIDE_PAD)
        .pb(bottom_pad);
    let mut items = items.into_iter();
    for (n, height) in rows {
        let mut line = row().w_full().items_start().gap(GAP);
        for (item, aspect) in items.by_ref().take(n) {
            line = line.child(el().w(sane_aspect(aspect) * height).min_w(0.0).child(item));
        }
        grid = grid.child(line);
    }
    grid
}

/// How many items each row takes, and its height. A row closes once its items, at the
/// height that fills `inner`, are no taller than a square tile; that height is used. The
/// last row, still short of the width, keeps the square tile's height.
pub fn row_breaks(aspects: &[f32], inner: f32, columns: usize) -> Vec<(usize, f32)> {
    let columns = columns.clamp(1, MAX_COLUMNS);
    let target = (inner - GAP * (columns - 1) as f32) / columns as f32;
    let mut rows = Vec::new();
    let (mut n, mut sum) = (0usize, 0.0f32);
    for a in aspects {
        n += 1;
        sum += sane_aspect(*a);
        let fit = (inner - GAP * (n - 1) as f32) / sum;
        if fit <= target {
            rows.push((n, fit));
            (n, sum) = (0, 0.0);
        }
    }
    if n > 0 {
        rows.push((n, target));
    }
    rows
}

/// The ratio a take's tile is drawn at.
pub fn tile_aspect(r: &GenerationResult) -> f32 {
    sane_aspect(recorded_aspect(r).unwrap_or(1.0))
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
        // The viewer borrows the picture (see `matched_if` below).
        s.viewer_fullscreen,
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
    _available: &[bool; 5],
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
        let blocker = s.action_blocker(a, r);
        let mut pill = ui::media_pill(
            g,
            a.label(),
            narrow,
            blocker.is_some(),
            t,
            move |s: &mut StudioApp| s.arm_action(a, &id, true),
        );
        if let Some(why) = blocker {
            pill = pill.help(why);
        }
        buttons = buttons.child(with_key(pill, selected, key));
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
            move |s: &mut StudioApp, tx: &mut Tx| {
                open_tile_menu(s, &id, "tile-more".into(), tx);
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
            move |s: &mut StudioApp, tx: &mut Tx| {
                s.select_result(&id);
                open_fullscreen_viewer(s, tx);
            },
        ),
        selected,
        "tile-detail",
    ));
    // Nothing sits on a picture until the pointer does. Then a soft scrim rises from the
    // bottom with what you can make from it, and three small tools sit top right.
    let overlay = col()
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .padding(8.)
        .group_opacity(0., 1.)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0., Color::TRANSPARENT),
                (0.55, Color::TRANSPARENT),
                (1., t.p.scrim_bottom),
            ],
        )
        .child(row().w_full().justify_end().child(top))
        .child(spacer())
        .child(with_key(buttons, selected, "image-actions"));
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
    let mut frame = el()
        .role("button")
        .label(r.title.clone())
        .w_full()
        .aspect_ratio(sane_aspect(aspect))
        .radius(TILE_RADIUS)
        .clip_rounded(TILE_RADIUS)
        .fill(t.p.well)
        .hover_group()
        .cursor(Cursor::Pointer)
        .press_scale(0.985)
        .transition(tile_entrance())
        .child(with_key(
            crate::compare::media(s, r, t, SurfaceFit::Fill)
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .transition(art_reveal())
                .matched_if(!s.viewer_fullscreen, format!("art-{}", r.id)),
            selected,
            // While the viewer holds the picture the tile's copy is a new element, so
            // the viewer's picture can fly out of the old one and back into the next.
            if s.viewer_fullscreen {
                "stage-artwork-lent"
            } else {
                "stage-artwork"
            },
        ))
        .child(overlay)
        .child(badges);
    // The ring marks the picture the prompt bar is working from, not the last one clicked.
    if s.source.as_deref() == Some(r.id.as_str()) {
        frame = frame.child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .radius(TILE_RADIUS)
                .border(2., t.p.accent_text)
                .a11y_hidden(),
        );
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
                // Scrolling back to a tile that gave up gives it a fresh set of tries.
                if s.asset_retry.get(&visible_id).is_some_and(|r| r.0 >= 5) {
                    s.asset_retry.remove(&visible_id);
                }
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
    let menu_id = id.clone();
    frame
        // A right-click (or control-click) opens the same menu as the More button, where
        // the pointer is, as a picture in Finder or Photos does.
        .on_secondary_press(move |s: &mut StudioApp, at: rune::PointerPress, tx: &mut Tx| {
            open_tile_menu(s, &menu_id, at.into(), tx)
        })
        // One press opens the picture; there is no select-then-open.
        .on_press(move |s: &mut StudioApp, tx: &mut Tx| {
            s.select_result(&id);
            open_fullscreen_viewer(s, tx)
        })
        .on_double_press(move |s: &mut StudioApp, tx: &mut Tx| {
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
    let aspect = live_aspect(s, job);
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
        .fill(t.p.line)
        // Accent, not the white media colour: over a light placeholder white vanishes.
        .child(el().h(3.).grow(frac).fill(t.p.accent))
        .child(el().grow(1. - frac));

    let elapsed = if started_at > 0.0 && now > started_at {
        now - started_at
    } else {
        0.0
    };
    let ring = if max_steps > 0 {
        progress_ring(frac, 14.0, t.p.glass_ink, t.p.glass_ink)
    } else {
        let mut spin = progress_ring(0.25, 14.0, t.p.glass_ink, t.p.glass_ink);
        if !reduced_motion {
            spin = spin.looping(LoopSpec::rotation(1.1));
        }
        spin
    };
    let mut pill = row()
        .pin(Some(8.0), Some(8.0), None, None)
        .h(26.0)
        .pl(6.0)
        .pr(9.0)
        .gap(7.0)
        .center_y()
        .radius(13.0)
        .fill(t.p.glass)
        .backdrop_blur(12.0)
        .child(ring)
        .child(
            text(if max_steps > 0 {
                format!("{step} / {max_steps}")
            } else {
                "Loading model".to_string()
            })
            .font(Type::NUM)
            .color(t.p.glass_ink),
        );
    if elapsed > 0.05 {
        pill = pill.child(
            text(format!("{elapsed:.0}s"))
                .font(Type::NUM)
                .color(t.p.glass_muted),
        );
    }

    // A soft band of light sweeps across while the picture is being made, and the
    // edge breathes in the accent colour, so a running tile never looks stuck.
    let sheen = if s.live_preview_image.is_some() {
        t.p.glass_ink.alpha(0.16)
    } else {
        t.p.ink.alpha(0.07)
    };
    let shimmer = (!reduced_motion).then(|| {
        el().absolute(0., 0.)
            .w_full()
            .h_full()
            .a11y_hidden()
            .linear_gradient(
                std::f32::consts::FRAC_PI_2 + 0.35,
                [
                    (0.0, Color::TRANSPARENT),
                    (0.38, Color::TRANSPARENT),
                    (0.5, sheen),
                    (0.62, Color::TRANSPARENT),
                    (1.0, Color::TRANSPARENT),
                ],
            )
            .looping(LoopSpec::slide(2.2, [-1.0, 0.0], [1.0, 0.0]).easing(rune::Easing::LINEAR))
    });
    let mut edge = el()
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .radius(radius)
        .a11y_hidden()
        .border(1.5, t.p.accent.alpha(0.7));
    if !reduced_motion {
        edge = edge.looping(LoopSpec::opacity(2.4, 0.0, 0.25, 1.0));
    }

    let pid = job.prompt_id.clone();
    let mut tile = el()
        .key(format!("filmstrip-{}", job.prompt_id))
        .label(job.workflow_name.clone())
        .hover_group()
        .w_full()
        .aspect_ratio(aspect)
        .radius(radius)
        .clip_rounded(radius)
        .fill(t.p.raised)
        .on_double_press(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
        .shadow(8.0, 28.0, t.p.accent.alpha(0.18))
        .transition(tile_entrance())
        .child(art);
    if let Some(shimmer) = shimmer {
        tile = tile.child(shimmer);
    }
    tile.child(edge)
        .child(scan)
        .child(pill)
        .child(
            ui::media_pill(
                &icons::CLOSE,
                "Stop this run",
                true,
                false,
                t,
                move |s: &mut StudioApp| s.cancel_queue_job(&pid),
            )
            .key("tile-stop")
            .pin(None, Some(8.), Some(8.), None)
            .group_opacity(0., 1.),
        )
}

fn build_queued_tile(s: &StudioApp, t: &StudioTheme, job: &QueuedJob, position: usize) -> El {
    let pid = job.prompt_id.clone();
    let aspect = job_aspect(s, job);
    // Jobs still waiting ahead of this one; the one running doesn't count, so the
    // first behind it reads "Up next".
    let waiting_ahead = s
        .queue
        .iter()
        .take(position.saturating_sub(1))
        .filter(|j| !j.running())
        .count();
    let label = job.state.label(Some(waiting_ahead + 1));
    col()
        .hover_group()
        .gap(4.)
        .key(format!("filmstrip-{}", job.prompt_id))
        .label(format!("{}: {label}", job.workflow_name))
        .w_full()
        .aspect_ratio(aspect)
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(t.p.raised)
        .outline(1., 0., t.p.line)
        .center()
        .child({
            // Waiting runs breathe slowly, so the queue reads as alive, not stalled.
            let words = text(label).font(Type::LABEL).color(t.p.muted);
            if s.reduced_motion.get() {
                words
            } else {
                words.looping(LoopSpec::opacity(2.8, position as f64 * 0.35, 0.55, 1.0))
            }
        })
        .child(
            text(job.workflow_name.clone())
                .font(Type::SMALL)
                .color(t.p.faint)
                .truncate(),
        )
        .child(
            ui::media_pill(
                &icons::CLOSE,
                "Remove from queue",
                true,
                false,
                t,
                move |s: &mut StudioApp| s.cancel_queue_job(&pid),
            )
            .pin(None, Some(8.), Some(8.), None)
            .group_opacity(0., 1.),
        )
}

/// A run that ended without an image: it failed, or someone stopped it. It stays
/// in the feed with what happened and what to do until it is retried or dismissed.
fn build_settled_tile(_s: &StudioApp, t: &StudioTheme, job: &QueuedJob) -> El {
    let failure = job.failure();
    let (title, hint) = match failure {
        Some(f) => (f.title.clone(), f.hint.clone()),
        None => (
            "Stopped".to_string(),
            "Nothing was saved from this run.".to_string(),
        ),
    };
    let tone = if failure.is_some() {
        t.p.danger
    } else {
        t.p.faint
    };
    let retry_id = job.prompt_id.clone();
    let dismiss_id = job.prompt_id.clone();
    let mut body = col()
        .w_full()
        .h_full()
        .padding(16.)
        .gap(6.)
        .justify_center()
        .child(
            row()
                .w_full()
                .gap(8.)
                .items_start()
                .child(el().mt(5.).size(8., 8.).radius(4.).fill(tone))
                .child(
                    text(title)
                        .font(Type::LABEL)
                        .color(t.p.ink)
                        .wrap()
                        .grow(1.)
                        .min_w(0.),
                ),
        )
        .child(text(hint).font(Type::SMALL).color(t.p.muted).wrap());
    if let Some(node) = failure.and_then(|f| f.node.clone()) {
        body = body.child(
            text(format!("At {node}"))
                .font(Type::SMALL)
                .color(t.p.faint)
                .truncate(),
        );
    }
    body = body.child(
        row()
            .mt(8.)
            .gap(6.)
            .child(
                ui::button(
                    "Retry",
                    ui::ButtonVariant::Secondary,
                    ui::ButtonSize::Sm,
                    job.prompt.is_empty(),
                    t,
                    move |s: &mut StudioApp| s.retry_settled(&retry_id),
                )
                .key("tile-retry"),
            )
            .child(
                ui::button(
                    "Dismiss",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Sm,
                    false,
                    t,
                    move |s: &mut StudioApp| s.dismiss_settled(&dismiss_id),
                )
                .key("tile-dismiss"),
            ),
    );
    el().key(format!("settled-{}", job.prompt_id))
        .label(format!("{}: {}", job.workflow_name, job.state.label(None)))
        .w_full()
        // As tall as what it says, not as tall as the picture it would have been.
        .min_h(120.)
        .max_h(400.)
        .transition(tile_entrance())
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(if failure.is_some() {
            t.p.danger_bg
        } else {
            t.p.raised
        })
        .outline(
            1.,
            0.,
            if failure.is_some() {
                t.p.danger.alpha(0.35)
            } else {
                t.p.line
            },
        )
        .child(body)
}

/// The running take's tile follows its source, else the settings it runs with now.
fn live_aspect(s: &StudioApp, job: &QueuedJob) -> f32 {
    job.parent
        .as_ref()
        .and_then(|id| s.take(id))
        .and_then(|r| recorded_aspect(r))
        .unwrap_or_else(|| run_aspect(s))
}

fn job_aspect(s: &StudioApp, job: &QueuedJob) -> f32 {
    job.parent
        .as_ref()
        .and_then(|id| s.take(id))
        .and_then(|r| recorded_aspect(r))
        .or_else(|| prompt_aspect(&job.prompt))
        .unwrap_or(1.)
}

fn with_key(el: El, keyed: bool, key: &'static str) -> El {
    if keyed { el.key(key) } else { el }
}

/// The take's shape: its recorded size, else the size its prompt asked for. Without
/// either a tile starts square and takes its real shape once the picture decodes.
fn recorded_aspect(res: &GenerationResult) -> Option<f32> {
    res.dimensions
        .filter(|d| d.width > 0 && d.height > 0)
        .map(|d| d.width as f32 / d.height as f32)
        .or_else(|| prompt_aspect(&res.prompt))
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.05 && aspect < 20.0 {
        // Panoramas and tall strips are cropped to a tile that still fits its controls.
        aspect.clamp(0.45, 2.4)
    } else {
        1.0
    }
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

/// What a take's More menu offers, in order, each with whether it can run now. Upscale has
/// no place on a clip, Delete none on a take this app can't remove.
pub fn tile_menu_entries(s: &StudioApp, r: &GenerationResult) -> Vec<(&'static str, bool)> {
    let mut out = Vec::new();
    for name in [
        "Upscale",
        "Reuse",
        "Prompt only",
        "Copy prompt",
        "Open in graph",
        "Use as workflow cover",
        "Delete",
    ] {
        if name == "Delete" && !s.can_delete_result(r) || name == "Upscale" && r.animated {
            continue;
        }
        // A still from a workflow that is still loaded can stand for it on Workflows.
        if name == "Use as workflow cover"
            && (r.animated
                || r.media != comfy_core::types::MediaKind::Image
                || crate::preset_art::workflow_of(s, r).is_none())
        {
            continue;
        }
        let enabled = name != "Upscale" || !s.choices(ActionKind::Upscale, Some(&r.id)).is_empty();
        out.push((name, enabled));
    }
    out
}

/// Run a More menu choice on the take `id`.
pub fn run_tile_menu(s: &mut StudioApp, id: &str, name: &str) {
    s.tile_menu = None;
    match name {
        "Upscale" => s.arm_action(ActionKind::Upscale, id, true),
        "Reuse" => s.reuse_result_all(id),
        "Prompt only" => s.reuse_result_prompt(id),
        "Copy prompt" => s.copy_result_prompt(id),
        "Open in graph" => s.open_result_in_graph(id),
        "Use as workflow cover" => {
            let workflow = s
                .results
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| crate::preset_art::workflow_of(s, r))
                .map(|w| w.id.clone());
            if let Some(w) = workflow {
                s.workflow_covers.insert(w, id.to_string());
                s.save_settings();
            }
        }
        "Delete" => s.delete_confirm_id = Some(id.to_string()),
        _ => {}
    }
}

/// Open a take's More menu: the system's own menu where there is one (macOS, Windows), at
/// `anchor`, else the app's drawn menu under the More button.
pub fn open_tile_menu(s: &mut StudioApp, id: &str, anchor: rune::PopupAnchor, tx: &mut Tx) {
    s.select_result(id);
    let Some(r) = s.results.iter().find(|r| r.id == id) else {
        return;
    };
    if !rune::popup_menu_supported() {
        s.tile_menu = Some(id.to_string());
        return;
    }
    let mut menu = rune::PopupMenu::new();
    for (name, enabled) in tile_menu_entries(s, r) {
        if name == "Delete" {
            menu = menu.separator();
        }
        menu = menu.item(rune::PopupItem::new(name, name).enabled(enabled));
    }
    let id = id.to_string();
    tx.popup_menu(menu, anchor, move |s: &mut StudioApp, picked, _| {
        if let Some(name) = picked {
            run_tile_menu(s, &id, name)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{GAP, column_count, row_breaks};

    #[test]
    fn rows_fill_the_width_in_order_and_the_last_keeps_the_tile_height() {
        // 1000 points, four squares a row: a square tile is 244 tall.
        let inner = 1000.0;
        let target = (inner - GAP * 3.0) / 4.0;
        let rows = row_breaks(&[0.75, 0.75, 0.75, 0.75, 0.75, 0.75, 1.0, 1.0], inner, 4);
        let counts: Vec<usize> = rows.iter().map(|r| r.0).collect();
        assert_eq!(counts, [6, 2]);
        // Six portraits fill the first row exactly, at a height no taller than a square.
        let (n, h) = rows[0];
        assert!(h <= target);
        assert!((0.75 * h * n as f32 + GAP * (n - 1) as f32 - inner).abs() < 0.01);
        assert_eq!(rows[1].1, target);
    }

    #[test]
    fn every_picture_gets_a_place_in_a_row() {
        let older = [1.0, 0.66, 1.5, 1.0, 0.75, 1.0];
        let mut newer = vec![0.75];
        newer.extend(older);
        let total = |rows: &[(usize, f32)]| rows.iter().map(|r| r.0).sum::<usize>();
        assert_eq!(total(&row_breaks(&older, 1200.0, 5)), older.len());
        assert_eq!(total(&row_breaks(&newer, 1200.0, 5)), newer.len());
    }

    #[test]
    fn feed_columns_follow_the_pane_width() {
        assert_eq!(column_count(300.0), 1);
        assert_eq!(column_count(864.0), 3);
        assert_eq!(column_count(1384.0), 5);
        assert_eq!(column_count(2504.0), 8);
    }
}

/// A ring that fills clockwise from twelve o'clock: `value` in 0..=1, drawn in
/// `ink` over a faint track of `track`.
fn progress_ring(value: f32, size: f32, ink: Color, track: Color) -> El {
    el().size(size, size)
        .role("progressbar")
        .child(
            icon(&RING_TRACK, size)
                .absolute(0.0, 0.0)
                .color(track)
                .opacity(0.25),
        )
        .child(icon(ring_arc(value), size).absolute(0.0, 0.0).color(ink))
}

static RING_TRACK: rune::Icon = rune::Icon {
    name: "studio-ring-track",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="2.2" fill="none"/>"#,
};

/// Arcs quantised to 2%, built once each (icons are static).
fn ring_arc(v: f32) -> &'static rune::Icon {
    use std::sync::Mutex;
    static CACHE: Mutex<Vec<Option<&'static rune::Icon>>> = Mutex::new(Vec::new());
    let step = (v.clamp(0.0, 1.0) * 50.0).round() as usize;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() < 51 {
        cache.resize(51, None);
    }
    if let Some(i) = cache[step] {
        return i;
    }
    let a = step as f32 / 50.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let (x, y) = (8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin());
    let large = u8::from(step > 25);
    let body: &'static str = match step {
        0 => "",
        50 => {
            r#"<circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="2.2" fill="none"/>"#
        }
        _ => Box::leak(
            format!(
                r#"<path d="M8 2A6 6 0 {large} 1 {x:.3} {y:.3}" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" fill="none"/>"#
            )
            .into_boxed_str(),
        ),
    };
    let i: &'static rune::Icon = Box::leak(Box::new(rune::Icon {
        name: "studio-ring-arc",
        view: 16.0,
        body,
    }));
    cache[step] = Some(i);
    i
}

trait MatchedIf {
    fn matched_if(self, on: bool, id: String) -> Self;
}

impl MatchedIf for El {
    /// A shared-element id only while `on`: the tile hands its picture to the viewer.
    fn matched_if(self, on: bool, id: String) -> Self {
        if on { self.matched(id) } else { self }
    }
}
