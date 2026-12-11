//! The Create page's working parts around the stage: the take bar under the picture,
//! the strip of this prompt's takes, and the side by side stage that puts the newest
//! take of each workflow next to the others.
//!
//! Create is where pictures are made; the Gallery holds the whole history. So Create
//! never lays out every take. It shows the run or the take you are looking at, and a
//! short strip of the takes made from the prompt you are writing (or the most recent
//! ones while the prompt matches none), so running one subject through several
//! workflows and comparing them takes no scrolling.

use crate::icons;
use crate::stage::MatchedIf;
use crate::state::{ActiveRunPhase, Page, QueuedJob, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui::{self, ButtonSize, ButtonVariant};
use crate::viewer::open_fullscreen_viewer;
use comfy_core::types::{ActionKind, GenerationResult};
use rune::{Cursor, El, SurfaceFit, Tx, col, el, icon, row, spacer, text};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Most takes the strip mounts. Older ones are a press away in the Gallery.
pub const STRIP_LIMIT: usize = 40;
/// Most workflows the side by side stage shows at once.
pub const SIDE_BY_SIDE_MAX: usize = 4;
/// The page height below which the strip gives way to the picture.
pub const STRIP_MIN_PAGE_H: f32 = 660.0;
/// Height of a strip thumbnail.
const THUMB_H: f32 = 60.0;

/// Which takes the strip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripScope {
    /// Takes whose subject matches the prompt being written.
    ThisPrompt,
    /// The draft matches no take (or is empty): the newest takes in the project.
    Recent,
}

#[derive(Clone)]
pub struct StripSet {
    pub scope: StripScope,
    /// Indices into `s.results`, newest first, at most [`STRIP_LIMIT`].
    pub indices: Rc<[usize]>,
    /// How many takes match in all, before the limit.
    pub total: usize,
}

thread_local! {
    static STRIP_CACHE: RefCell<Option<(u64, StripSet)>> = const { RefCell::new(None) };
}

/// A prompt's subject for matching: the head (quality, rating and trigger tags) left
/// out, case and spacing folded, so "masterpiece, 1girl, red coat" from one workflow and
/// "1girl, red coat" from another read as the same subject.
pub fn subject_key(text: &str, known: &comfy_core::prompt_head::KnownHeads) -> String {
    let (_, subject) = comfy_core::prompt_head::split_head_known(text, known);
    let subject = if subject.trim().is_empty() { text } else { subject };
    subject
        .split(',')
        .map(|tag| tag.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())
        .filter(|tag| !tag.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The strip's takes for the active project and the current draft. Cached until a take
/// lands or the draft changes, so a frame never re-reads every prompt.
pub fn strip_set(s: &StudioApp) -> StripSet {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.takes_revision.hash(&mut h);
    s.results.len().hash(&mut h);
    s.active_project.hash(&mut h);
    s.prompt_edit.text.hash(&mut h);
    s.workflows.len().hash(&mut h);
    let key = h.finish();
    if let Some(hit) = STRIP_CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, set)| set.clone())
    }) {
        return hit;
    }
    let set = compute_strip_set(s);
    STRIP_CACHE.with(|c| *c.borrow_mut() = Some((key, set.clone())));
    set
}

fn compute_strip_set(s: &StudioApp) -> StripSet {
    let project = s.project_indices(&s.active_project, false);
    let known = s.known_heads();
    let draft = subject_key(&s.prompt_edit.text, &known);
    if !draft.is_empty() {
        let matched: Vec<usize> = project
            .iter()
            .copied()
            .filter(|i| subject_key(&s.results[*i].title, &known) == draft)
            .collect();
        if !matched.is_empty() {
            let total = matched.len();
            return StripSet {
                scope: StripScope::ThisPrompt,
                indices: matched.into_iter().take(STRIP_LIMIT).collect(),
                total,
            };
        }
    }
    StripSet {
        scope: StripScope::Recent,
        indices: project.iter().copied().take(STRIP_LIMIT).collect(),
        total: project.len(),
    }
}

/// The jobs of this project still queued or running, the running one first.
fn project_jobs(s: &StudioApp) -> Vec<&QueuedJob> {
    let mut jobs: Vec<&QueuedJob> = s.queue.iter().filter(|j| s.job_in_project(j)).collect();
    let live = live_id(s);
    jobs.sort_by_key(|j| Some(j.prompt_id.as_str()) != live);
    jobs
}

fn live_id(s: &StudioApp) -> Option<&str> {
    match &s.run_phase {
        ActiveRunPhase::Running { prompt_id, .. } => Some(prompt_id.as_str()),
        _ => None,
    }
}

fn live_frac(s: &StudioApp) -> f32 {
    match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } if *max_steps > 0 => (*step as f32 / *max_steps as f32).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// A short workflow label, as the quick switcher shortens it.
fn workflow_label(s: &StudioApp, name: &str) -> String {
    let names: Vec<String> = s.workflows.iter().map(|w| w.name.clone()).collect();
    crate::composer::quick_label(name, &names)
}

fn aspect_of(r: &GenerationResult) -> f32 {
    r.dimensions
        .filter(|d| d.width > 0 && d.height > 0)
        .map(|d| d.width as f32 / d.height as f32)
        .unwrap_or(1.0)
        .clamp(0.45, 2.4)
}

fn meta_line(r: &GenerationResult) -> String {
    let mut parts = Vec::new();
    if let Some(d) = r.dimensions {
        parts.push(format!("{} × {}", d.width, d.height));
    }
    if r.animated {
        let secs = r.frame_count.unwrap_or(0) as f32 / r.frame_rate.unwrap_or(24.0);
        parts.push(format!("{secs:.1} s clip"));
    } else if let Some(secs) = r.duration_secs {
        parts.push(format!("{secs:.1} s"));
    }
    parts.join(" · ")
}

/// Load a take's picture while its element is on screen, pinning it per holder so a take
/// shared between the stage and strip stays resident until every visible copy leaves view.
fn loads_when_visible(e: El, id: &str, holder: impl Into<String>, single_slot: bool) -> El {
    let id = id.to_string();
    let holder = holder.into();
    e.on_visible(move |s: &mut StudioApp, on, _| {
        if single_slot {
            s.set_slot_image_visible(&id, &holder, on);
        } else {
            s.set_image_visible(&id, &holder, on);
        }
        if on {
            if s.asset_retry.get(&id).is_some_and(|r| r.0 >= 5) {
                s.asset_retry.remove(&id);
            }
            s.ensure_result_asset_loaded(&id);
        }
    })
}

/// Select a take, open it in the Gallery and bring its tile into view.
pub fn show_in_gallery(s: &mut StudioApp, id: &str, tx: &mut Tx) {
    s.select_result(id);
    s.page = Page::Gallery;
    if let Some(pid) = s.take(id).map(|r| r.prompt_id.clone()) {
        tx.scroll_into_view(format!("filmstrip-{pid}"));
    }
}

/// The take the take bar acts on: in one picture, what the stage shows; side by side,
/// the selected cell.
pub fn focus_take(s: &StudioApp) -> Option<&GenerationResult> {
    if s.single_view {
        crate::viewer::shown(s).res
    } else {
        let cells = side_cells(s);
        let selected = s.selected_result_id.as_deref();
        cells
            .iter()
            .filter_map(|c| c.take)
            .find(|r| Some(r.id.as_str()) == selected)
            .or_else(|| cells.iter().find_map(|c| c.take))
    }
}

// The take bar ---------------------------------------------------------------------

/// One row under the stage with what you can do with the take on it: reuse its prompt
/// and settings, vary, edit or animate it, run it again, keep it, compare it, find it in
/// the Gallery or open it in the viewer. Labels drop to icons when the page is narrow.
pub fn take_bar(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let bar = row()
        .key("create-take-bar")
        .w_full()
        .h(44.0)
        .px(20.0)
        .gap(4.0)
        .center_y();
    let Some(r) = focus_take(s) else {
        let line = match (&s.run_phase, project_jobs(s).first()) {
            (ActiveRunPhase::Running { .. }, Some(job)) => {
                format!("Making with {}", workflow_label(s, &job.workflow_name))
            }
            _ => String::new(),
        };
        return bar.child(text(line).font(Type::SMALL).color(t.p.muted));
    };
    let narrow = width < 880.0;
    let compact = width < 700.0;
    let id = r.id.clone();
    let mut bar = bar;
    // Side by side, each column already names its workflow and size.
    if !compact && s.single_view {
        bar = bar.child(
            col()
                .min_w(0.0)
                .shrink()
                .gap(1.0)
                .child(
                    text(workflow_label(s, &r.workflow))
                        .font(Type::LABEL)
                        .color(t.p.ink)
                        .truncate(),
                )
                .child(text(meta_line(r)).font(Type::NUM).color(t.p.faint).truncate()),
        );
    }
    bar = bar.child(spacer());

    let labelled = |glyph: &'static rune::Icon,
                    label: &str,
                    key: &'static str,
                    disabled: Option<String>,
                    press: Box<dyn Fn(&mut StudioApp, &mut Tx)>| {
        let press = move |s: &mut StudioApp, tx: &mut Tx| press(s, tx);
        let b = if narrow {
            ui::icon_button(glyph, label, false, disabled.is_some(), t, press)
        } else {
            ui::button_icon(
                glyph,
                label,
                ButtonVariant::Ghost,
                ButtonSize::Sm,
                disabled.is_some(),
                t,
                press,
            )
            .help(label.to_string())
        };
        let b = if let Some(why) = disabled { b.help(why) } else { b };
        b.key(key)
    };

    {
        let id = id.clone();
        bar = bar.child(labelled(
            &icons::COMPOSE,
            "Reuse",
            "take-reuse",
            r.prompt.is_empty().then(|| "This take kept no settings".to_string()),
            Box::new(move |s, _| s.reuse_result_all(&id)),
        ));
    }
    if !r.animated {
        for (a, g, key) in [
            (ActionKind::Vary, &icons::VARY, "tile-vary"),
            (ActionKind::Edit, &icons::EDIT, "tile-edit"),
            (ActionKind::Animate, &icons::ANIMATE, "tile-animate"),
        ] {
            let id = id.clone();
            bar = bar.child(labelled(
                g,
                a.label(),
                key,
                s.action_blocker(a, r),
                Box::new(move |s, _| s.arm_action(a, &id, true)),
            ));
        }
    }
    if !r.prompt.is_empty() {
        let id = id.clone();
        bar = bar.child(labelled(
            &icons::RERUN,
            "Rerun",
            "tile-rerun",
            None,
            Box::new(move |s, _| s.rerun(&id)),
        ));
    }
    bar = bar.child(el().w(8.0));
    let fav = s.favorites.contains(&id);
    {
        let id = id.clone();
        bar = bar.child(
            ui::icon_button(
                if fav { &icons::STAR } else { &icons::STAR_OFF },
                if fav { "Unfavorite" } else { "Favorite" },
                false,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_favorite(&id),
            )
            .key("tile-favorite"),
        );
    }
    {
        let id = id.clone();
        let in_tray = s.tray().iter().any(|x| x == &id);
        bar = bar.child(
            ui::icon_button(
                &icons::COMPARE,
                if in_tray { "Remove from compare" } else { "Add to compare" },
                in_tray,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_compare(&id),
            )
            .key("tile-compare"),
        );
    }
    {
        let id = id.clone();
        bar = bar.child(
            ui::icon_button(
                &icons::GALLERY,
                "Show in Gallery",
                false,
                false,
                t,
                move |s: &mut StudioApp, tx: &mut Tx| show_in_gallery(s, &id, tx),
            )
            .key("take-in-gallery"),
        );
    }
    {
        let id = id.clone();
        bar = bar.child(
            ui::icon_button(
                &icons::EXPAND,
                "Open in viewer (F)",
                false,
                false,
                t,
                move |s: &mut StudioApp, tx: &mut Tx| {
                    s.select_result(&id);
                    open_fullscreen_viewer(s, tx)
                },
            )
            .key("tile-detail"),
        );
    }
    {
        let id = id.clone();
        bar = bar.child(
            ui::icon_button(
                &icons::MORE,
                "More",
                false,
                false,
                t,
                move |s: &mut StudioApp, tx: &mut Tx| {
                    crate::stage::open_tile_menu(s, &id, "tile-more".into(), tx)
                },
            )
            .key("tile-more"),
        );
    }
    bar
}

// Runs that stopped or failed ------------------------------------------------------

/// The newest run of this project that failed or was stopped, as one quiet line above
/// the take bar with Retry and Dismiss. Nothing is drawn while there is none.
pub fn settled_notice(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    let mut jobs = s.settled.iter().filter(|j| s.job_in_project(j));
    let job = jobs.next()?;
    let more = jobs.count();
    let failure = job.failure();
    let (title, hint) = match failure {
        Some(f) => (f.title.clone(), f.hint.clone()),
        None => ("Stopped".to_string(), "Nothing was saved from this run.".to_string()),
    };
    let tone = if failure.is_some() { t.p.danger } else { t.p.faint };
    let retry_id = job.prompt_id.clone();
    let dismiss_id = job.prompt_id.clone();
    let mut line = row()
        .key(format!("settled-{}", job.prompt_id))
        .label(format!("{}: {}", job.workflow_name, job.state.label(None)))
        .w_full()
        .max_w(760.0)
        .h(40.0)
        .pl(14.0)
        .pr(6.0)
        .gap(10.0)
        .center_y()
        .radius(StudioTheme::R_MD)
        .fill(if failure.is_some() { t.p.danger_bg } else { t.p.raised })
        .transition(crate::stage::tile_entrance())
        .child(el().size(8.0, 8.0).radius(4.0).fill(tone))
        .child(text(title).font(Type::LABEL).color(t.p.ink))
        .child(
            text(hint)
                .font(Type::SMALL)
                .color(t.p.muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if more > 0 {
        line = line.child(text(format!("+{more}")).font(Type::NUM).color(t.p.faint));
    }
    line = line
        .child(
            ui::button(
                "Retry",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                job.prompt.is_empty(),
                t,
                move |s: &mut StudioApp| s.retry_settled(&retry_id),
            )
            .key("tile-retry"),
        )
        .child(
            ui::button(
                "Dismiss",
                ButtonVariant::Ghost,
                ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| s.dismiss_settled(&dismiss_id),
            )
            .key("tile-dismiss"),
        );
    Some(el().w_full().px(20.0).pt(6.0).center().child(line))
}

// The strip ------------------------------------------------------------------------

/// The strip under the stage: runs on their way, then this prompt's takes (or the
/// newest ones), small enough to pick between at a glance. A press puts a take on the
/// stage, a double press opens the viewer, and "Gallery" leads to everything else.
pub fn strip(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let set = strip_set(s);
    let shown_id = focus_take(s).map(|r| r.id.clone());
    let jobs = project_jobs(s);
    let live = live_id(s);
    let live_anim = s.background_animations_active();

    let mut thumbs = row().key("filmstrip").gap(6.0).center_y().pr(4.0);
    for job in &jobs {
        let is_live = Some(job.prompt_id.as_str()) == live;
        let mut th = el()
            .key(format!("filmstrip-{}", job.prompt_id))
            .role("img")
            .label(if is_live { "Making" } else { "Queued" })
            .help(format!(
                "{} · {}",
                workflow_label(s, &job.workflow_name),
                if is_live { "making" } else { "queued" }
            ))
            .size(THUMB_H, THUMB_H)
            .radius(StudioTheme::R_SM)
            .clip_rounded(StudioTheme::R_SM)
            .fill(t.p.raised)
            .center()
            .transition(crate::stage::tile_entrance());
        if is_live {
            th = th
                .child(match &s.live_preview_image {
                    Some(img) => el()
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .pixels_fit(img.pixels(), SurfaceFit::Fill),
                    None => el().absolute(0.0, 0.0).w_full().h_full().child(
                        crate::dither::tile(
                            t,
                            crate::dither::Look::Developing(live_frac(s)),
                            live_anim,
                        ),
                    ),
                })
                .child(
                    row()
                        .pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h(3.0)
                        .fill(t.p.line_strong)
                        .child(el().h_full().grow(live_frac(s).max(0.001)).fill(t.p.accent))
                        .child(el().grow((1.0 - live_frac(s)).max(0.001))),
                )
                .child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .radius(StudioTheme::R_SM)
                        .border(1.5, t.p.accent.alpha(0.7))
                        .a11y_hidden(),
                );
        } else {
            th = th.child(icon(&icons::CLOCK, 16.0).color(t.p.faint));
        }
        thumbs = thumbs.child(th);
    }
    for i in set.indices.iter() {
        let r = &s.results[*i];
        let w = (aspect_of(r) * THUMB_H).clamp(40.0, 120.0);
        let on = shown_id.as_deref() == Some(r.id.as_str());
        let id = r.id.clone();
        let twice = r.id.clone();
        let mut th = el()
            .key(format!("filmstrip-{}", r.prompt_id))
            .role("button")
            .label(r.title.clone())
            .help(format!("{} · {}", workflow_label(s, &r.workflow), meta_line(r)))
            .size(w, THUMB_H)
            .radius(StudioTheme::R_SM)
            .clip_rounded(StudioTheme::R_SM)
            .fill(t.p.well)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .press_scale(0.97)
            .transition(crate::stage::tile_entrance())
            .child(
                crate::compare::media(s, r, t, SurfaceFit::Fill)
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full(),
            )
            .on_press(move |s: &mut StudioApp| crate::viewer::view_take(s, &id))
            .on_double_press(move |s: &mut StudioApp, tx: &mut Tx| {
                s.select_result(&twice);
                open_fullscreen_viewer(s, tx)
            });
        if on {
            th = th.child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(StudioTheme::R_SM)
                    .border(2.0, t.p.accent_text)
                    .a11y_hidden(),
            );
        }
        if s.favorites.contains(&r.id) {
            th = th.child(
                el().pin(None, Some(4.0), Some(4.0), None)
                    .size(16.0, 16.0)
                    .radius(8.0)
                    .center()
                    .fill(t.p.glass)
                    .child(icon(&icons::STAR, 10.0).color(t.p.media_favorite)),
            );
        }
        thumbs = thumbs.child(loads_when_visible(th, &r.id, "create-strip", false));
    }

    let (title, count) = match set.scope {
        StripScope::ThisPrompt => ("This prompt", set.total),
        StripScope::Recent => ("Recent", set.total),
    };
    let narrow = width < 700.0;
    let mut strip = row()
        .key("create-strip")
        .w_full()
        .h(THUMB_H + 24.0)
        .px(20.0)
        .gap(14.0)
        .center_y();
    if !narrow {
        strip = strip.child(
            col()
                .key("create-strip-scope")
                .w(92.0)
                .gap(2.0)
                .child(text(title).font(Type::LABEL).color(t.p.muted))
                .child(
                    text(if count == 1 {
                        "1 take".to_string()
                    } else {
                        format!("{count} takes")
                    })
                    .font(Type::NUM)
                    .color(t.p.faint),
                ),
        );
    }
    strip
        .child(
            el().key("image-well")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .center_y()
                .child(thumbs.scroll_x().w_full().py(4.0).pl(4.0)),
        )
        .child({
            let b = if narrow {
                ui::icon_button(
                    &icons::GALLERY,
                    "Everything in the Gallery",
                    false,
                    false,
                    t,
                    |s: &mut StudioApp| s.page = Page::Gallery,
                )
            } else {
                ui::button_icon(
                    &icons::GALLERY,
                    "Gallery",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| s.page = Page::Gallery,
                )
                .help("Everything in the Gallery".to_string())
            };
            b.key("create-open-gallery")
        })
}

// Side by side ---------------------------------------------------------------------

/// One column of the side by side stage.
pub struct SideCell<'a> {
    /// The workflow's name, as takes record it.
    pub workflow: String,
    pub take: Option<&'a GenerationResult>,
    /// A run of this workflow on its way: the job and whether it is the live one.
    pub job: Option<(&'a QueuedJob, bool)>,
}

/// The columns side by side: one per workflow among the strip's takes and the runs on
/// their way, at most [`SIDE_BY_SIDE_MAX`], in the quick switcher's order so a column
/// stays put as new takes land. Each shows the selected take when it is that workflow's,
/// else the workflow's newest. The active workflow gets an empty column when there is
/// room, so switching shows where the next take will go.
pub fn side_cells(s: &StudioApp) -> Vec<SideCell<'_>> {
    let set = strip_set(s);
    let mut cells: Vec<SideCell<'_>> = Vec::new();
    let live = live_id(s);
    for job in project_jobs(s) {
        if !cells.iter().any(|c| c.workflow == job.workflow_name) {
            cells.push(SideCell {
                workflow: job.workflow_name.clone(),
                take: None,
                job: Some((job, Some(job.prompt_id.as_str()) == live)),
            });
        }
    }
    let selected = s.selected_result_id.as_deref();
    for i in set.indices.iter() {
        let r = s.results[*i].as_ref();
        match cells.iter_mut().find(|c| c.workflow == r.workflow) {
            Some(c) => {
                if Some(r.id.as_str()) == selected {
                    c.take = Some(r);
                } else if c.take.is_none() {
                    c.take = Some(r);
                }
            }
            None => cells.push(SideCell {
                workflow: r.workflow.clone(),
                take: Some(r),
                job: None,
            }),
        }
    }
    // A take picked elsewhere (the strip, the viewer, arrow keys) always shows, in its
    // workflow's column, even when it was made from another prompt.
    if let Some(r) = selected.and_then(|id| s.take(id))
        && s.feed_results().len() > 0
        && !cells.iter().any(|c| c.take.is_some_and(|t| t.id == r.id))
    {
        match cells.iter_mut().find(|c| c.workflow == r.workflow) {
            Some(c) => c.take = Some(r),
            None => cells.push(SideCell {
                workflow: r.workflow.clone(),
                take: Some(r),
                job: None,
            }),
        }
    }
    if let Some(active) = s.active_workflow().map(|w| w.name.clone())
        && !cells.iter().any(|c| c.workflow == active)
    {
        cells.push(SideCell {
            workflow: active,
            take: None,
            job: None,
        });
    }
    let order: Vec<String> = s.quick_all().iter().map(|w| w.name.clone()).collect();
    // Running and queued columns stay first among equals; otherwise the switcher's order.
    cells.sort_by_key(|c| order.iter().position(|n| *n == c.workflow).unwrap_or(usize::MAX));
    // Keep the live run and the active workflow when trimming to the limit.
    let active = s.active_workflow().map(|w| w.name.clone());
    while cells.len() > SIDE_BY_SIDE_MAX {
        let drop = cells
            .iter()
            .rposition(|c| {
                c.job.is_none()
                    && Some(&c.workflow) != active.as_ref()
                    && c.take.is_none_or(|t| Some(t.id.as_str()) != selected)
            })
            .unwrap_or(cells.len() - 1);
        cells.remove(drop);
    }
    cells
}

/// The side by side stage: each workflow's newest take for this prompt in its own
/// column, named underneath. A press on a name switches to that workflow, keeping the
/// prompt, so the next run fills its column.
pub fn side_by_side(s: &StudioApp, t: &StudioTheme) -> El {
    let cells = side_cells(s);
    let live_anim = s.background_animations_active();
    let active = s.active_workflow().map(|w| w.name.clone());
    let selected = focus_take(s).map(|r| r.id.clone());
    let content_w =
        rune::memo::window_layout_with("studio-app-mode", |[_, _, w, _]| w).unwrap_or(1440.0);
    let side_pad = if content_w >= 760.0 { 32.0 } else { 16.0 };
    let names: Vec<String> = s.workflows.iter().map(|w| w.name.clone()).collect();

    let mut columns = row()
        .key("create-sbs")
        .role("group")
        .label("Side by side")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .px(side_pad)
        .pt(4.0);
    // Size every picture from the stage measured last frame: each as large as its column
    // and the height allow, all standing on one shelf as tall as the tallest, and the
    // shelf with its names centred in the stage. Before the first layout, the frames
    // fit themselves.
    const CAPTION_H: f32 = 56.0;
    let aspects: Vec<f32> = cells
        .iter()
        .map(|c| c.take.map(aspect_of).unwrap_or_else(|| crate::viewer::run_aspect(s)))
        .collect();
    let sizes: Option<Vec<(f32, f32)>> =
        rune::memo::layout_with("create-sbs", |[_, _, w, h]| (w, h)).map(|(w, h)| {
            let n = cells.len().max(1) as f32;
            let cell_w = ((w - 2.0 * side_pad - 12.0 * (n - 1.0)) / n).max(40.0);
            let max_h = (h - 4.0 - CAPTION_H - 6.0).max(40.0);
            aspects
                .iter()
                .map(|a| {
                    let fh = max_h.min(cell_w / a);
                    (fh * a, fh)
                })
                .collect()
        });
    let shelf = sizes
        .as_ref()
        .map(|v| v.iter().fold(0.0f32, |m, (_, h)| m.max(*h)));
    if shelf.is_some() {
        columns = columns.center_y();
    }
    for (i, cell) in cells.iter().enumerate() {
        let is_active = active.as_deref() == Some(cell.workflow.as_str());
        let is_selected = cell.take.is_some_and(|r| Some(&r.id) == selected.as_ref());
        let label = crate::composer::quick_label(&cell.workflow, &names);

        let media: El = match (cell.job, cell.take) {
            (Some((job, true)), take) => {
                let frac = live_frac(s);
                let (step, max) = match &s.run_phase {
                    ActiveRunPhase::Running {
                        step, max_steps, ..
                    } => (*step, *max_steps),
                    _ => (0, 0),
                };
                // Until a step frame arrives, the column keeps what it showed before the
                // run (its newest take, else the source being worked on) with nothing
                // over it; with neither, the quiet developing field.
                let held = take.or_else(|| job.parent.as_deref().and_then(|id| s.take(id)));
                let art = match (&s.live_preview_image, held) {
                    (Some(img), _) => el()
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .pixels_fit(img.pixels(), SurfaceFit::Fill),
                    (None, Some(p)) => el().absolute(0.0, 0.0).w_full().h_full().child(
                        loads_when_visible(
                            crate::compare::media(s, p, t, SurfaceFit::Fill)
                                .key(format!("sbs-media-{i}-{}", p.id))
                                .w_full()
                                .h_full(),
                            &p.id,
                            format!("create-sbs-{i}"),
                            true,
                        ),
                    ),
                    (None, None) => el().absolute(0.0, 0.0).w_full().h_full().child(
                        crate::dither::well(t, crate::dither::Look::Developing(frac), live_anim),
                    ),
                };
                let previewing = s.live_preview_image.is_some();
                let mut m = el()
                    .key("sbs-live")
                    .label(format!("{} making, step {step} of {max}", label))
                    .w_full()
                    .h_full()
                    .fill(t.p.well)
                    .child(art);
                if previewing {
                    m = m.child(
                        el().pin(Some(10.0), Some(10.0), None, None).child(ui::media_badge(
                            &if max > 0 {
                                format!("{step} / {max}")
                            } else {
                                "Loading model".to_string()
                            },
                            Some(t.p.live),
                            t,
                        )),
                    );
                    if job.action != ActionKind::Create {
                        m = m.child(el().pin(None, Some(10.0), Some(10.0), None).child(
                            ui::media_badge(job.action.running_label(), None, t),
                        ));
                    }
                }
                // The one cue on the picture: a thin line along its bottom edge, so the
                // working column is clear among the others.
                m.child(
                    row()
                        .pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h(3.0)
                        .fill(t.p.line_strong)
                        .child(el().h_full().grow(frac.max(0.001)).fill(t.p.accent))
                        .child(el().grow((1.0 - frac).max(0.001))),
                )
            }
            (_, Some(r)) => {
                let id = r.id.clone();
                let twice = r.id.clone();
                let mut m = el()
                    .key(format!("sbs-take-{i}"))
                    .role("button")
                    .label(format!("{label}: {}", r.title))
                    .w_full()
                    .h_full()
                    .fill(t.p.well)
                    .cursor(Cursor::Pointer)
                    .transition(crate::stage::art_reveal())
                    .child(loads_when_visible(
                        crate::compare::media(s, r, t, SurfaceFit::Fill)
                            .key(format!("sbs-media-{i}-{}", r.id))
                            .absolute(0.0, 0.0)
                            .w_full()
                            .h_full(),
                        &r.id,
                        format!("create-sbs-{i}"),
                        true,
                    ))
                    .on_press(move |s: &mut StudioApp| s.select_result(&id))
                    .on_double_press(move |s: &mut StudioApp, tx: &mut Tx| {
                        s.select_result(&twice);
                        open_fullscreen_viewer(s, tx)
                    });
                if let Some((_, false)) = cell.job {
                    m = m.child(
                        el().pin(Some(10.0), Some(10.0), None, None)
                            .child(ui::media_badge("Queued", None, t)),
                    );
                }
                if s.favorites.contains(&r.id) {
                    m = m.child(
                        el().pin(None, Some(10.0), Some(10.0), None)
                            .size(24.0, 24.0)
                            .radius(12.0)
                            .center()
                            .fill(t.p.glass)
                            .child(icon(&icons::STAR, 14.0).color(t.p.media_favorite)),
                    );
                }
                m
            }
            (Some((_, false)), None) => el()
                .w_full()
                .h_full()
                .fill(t.p.raised)
                .center()
                .child(text("Queued").font(Type::LABEL).color(t.p.muted)),
            (None, None) => col()
                .key(format!("sbs-empty-{i}"))
                .w_full()
                .h_full()
                .fill(t.p.raised)
                .center()
                .gap(8.0)
                .child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .child(crate::dither::well(t, crate::dither::Look::Pool, false)),
                )
                .child(
                    text("Nothing from this one yet")
                        .font(Type::LABEL)
                        .color(t.p.muted),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(ui::keycap("mod+enter", t))
                        .child(text("to make it").font(Type::SMALL).color(t.p.faint)),
                ),
        };
        // Each picture keeps its own shape inside its column, so a square take beside a
        // portrait one reads as what each workflow made, with no bars.
        let mut frame = match sizes.as_ref().map(|v| v[i]) {
            Some((w, h)) => el().size(w, h),
            None => el().aspect_fit(aspects[i]),
        };
        frame = frame
            .radius(StudioTheme::R_LG)
            .clip_rounded(StudioTheme::R_LG)
            .fill(t.p.well)
            .child(media);
        if let Some(r) = cell.take.filter(|_| is_selected) {
            // The selected column lends its picture to the viewer, so opening and closing
            // it flies the picture between the two.
            frame = frame
                .matched_if(!s.viewer_fullscreen && cell.job.is_none_or(|(_, live)| !live), format!("art-{}", r.id))
                .key(if s.viewer_fullscreen { "stage-artwork-lent" } else { "stage-artwork" });
            if cells.len() > 1 {
                // Drawn inside the frame: an outline outside it would be clipped.
                frame = frame.child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .radius(StudioTheme::R_LG)
                        .border(2.0, t.p.accent_text)
                        .a11y_hidden(),
                );
            }
        }
        // Pictures stand on one line, so each name sits right under its picture.
        let frame = match shelf {
            Some(h) => col().w_full().h(h).justify_end().items_center().child(frame),
            None => col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .justify_end()
                .items_center()
                .child(frame),
        };

        let workflow_id = s
            .workflows
            .iter()
            .find(|w| w.name == cell.workflow)
            .map(|w| w.id.clone());
        let meta = cell.take.map(meta_line).unwrap_or_default();
        let mut name = row()
            .key(format!("sbs-use-{i}"))
            .role("button")
            .label(format!("Use {label}"))
            .h(28.0)
            .px(8.0)
            .gap(6.0)
            .radius(StudioTheme::R_SM)
            .center_y()
            .min_w(0.0)
            .shrink();
        if is_active {
            name = name.child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text));
        }
        name = name.child(
            text(label.clone())
                .font(Type::LABEL)
                .color(if is_active { t.p.ink } else { t.p.muted })
                .truncate(),
        );
        if let Some(id) = workflow_id.filter(|_| !is_active) {
            name = name
                .help(format!("Switch to {label}, keeping the prompt"))
                .cursor(Cursor::Pointer)
                .hover(t.p.hover)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_press(move |s: &mut StudioApp| {
                    s.switch_workflow_keeping_prompt(&id);
                    s.note_quick_use(&id);
                });
        } else if is_active {
            name = name.help("The workflow the next run uses".to_string());
        }
        // Name and size sit centred under the picture, whatever its shape.
        let caption = col()
            .w_full()
            .h(CAPTION_H)
            .pt(8.0)
            .gap(2.0)
            .items_center()
            .child(name)
            .child(text(meta).font(Type::NUM).color(t.p.faint).truncate());

        columns = columns.child(
            col()
                .key(format!("sbs-cell-{i}"))
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(frame)
                .child(caption),
        );
    }

    // The same capsule the one picture view has: progress, the panel and the viewer.
    let docked = !s.viewer_fullscreen && crate::panel::panel_open(s, crate::viewer::Host::Feed);
    let mut capsule = row()
        .key("sbs-controls")
        .h(32.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .child(
            text(match cells.len() {
                1 => "1 workflow".to_string(),
                n => format!("{n} workflows"),
            })
            .font(Type::NUM)
            .color(t.p.muted),
        );
    if matches!(s.run_phase, ActiveRunPhase::Running { .. }) {
        capsule = capsule.child(
            row()
                .gap(6.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text))
                .child(ui::progress(live_frac(s), 72.0, t)),
        );
    }
    capsule = capsule.child(
        ui::icon_button(
            &icons::SIDEBAR,
            &format!(
                "Show or hide the panel ({})",
                crate::shortcuts::format_chord("mod+.")
            ),
            docked,
            false,
            t,
            |s: &mut StudioApp| crate::panel::toggle_panel(s, crate::viewer::Host::Feed),
        )
        .key("panel-toggle"),
    );

    col()
        .key("create-sbs-stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            row()
                .w_full()
                .h(52.0)
                .px(side_pad)
                .pt(8.0)
                .center_y()
                .child(spacer())
                .child(capsule)
                .child(spacer()),
        )
        .child(columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subjects_match_across_heads_case_and_spacing() {
        let known = comfy_core::prompt_head::KnownHeads::default();
        let a = subject_key("masterpiece, best quality, 1girl,  red coat , snow", &known);
        let b = subject_key("1girl, Red coat, snow", &known);
        assert_eq!(a, b);
        assert_ne!(a, subject_key("1girl, blue coat, snow", &known));
    }

    #[test]
    fn an_empty_prompt_has_an_empty_subject() {
        let known = comfy_core::prompt_head::KnownHeads::default();
        assert!(subject_key("   ", &known).is_empty());
    }
}
