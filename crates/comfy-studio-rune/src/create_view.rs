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

// The comparison grid ---------------------------------------------------------------

/// Space between columns of the comparison grid.
pub const GRID_COL_GAP: f32 = 16.0;
/// Space between rows of the comparison grid.
pub const GRID_ROW_GAP: f32 = 18.0;
/// Height of the name and size under each picture.
pub const GRID_CAPTION_H: f32 = 52.0;
/// Widest an empty slot gets beside pictures on one row.
pub const GRID_SLOT_W: f32 = 220.0;
/// Tallest an empty slot gets when it has a row to itself.
pub const GRID_SLOT_ROW_H: f32 = 140.0;
/// A layout whose pictures would be shorter than this is not considered.
const GRID_MIN_FRAME_H: f32 = 72.0;

/// One cell of a planned comparison grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridCell {
    pub row: usize,
    /// The cell's width, which its caption shares.
    pub cell_w: f32,
    /// The picture's size, fitted to its own aspect inside the cell.
    pub frame: (f32, f32),
}

/// Where each comparison cell goes: how many columns, and each picture's size.
#[derive(Clone, Debug, PartialEq)]
pub struct GridPlan {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<GridCell>,
    /// Each row's shelf: the tallest picture in it, so captions line up along the row.
    pub shelves: Vec<f32>,
    /// The total picture area of the cells that hold a take or a run.
    pub score: f32,
}

fn fit(a: f32, w: f32, h: f32) -> (f32, f32) {
    let a = a.max(0.01);
    let fw = w.min(h * a).max(1.0);
    (fw.floor(), (fw / a).floor())
}

/// Lay `aspects.len()` cells out in `cols` columns inside `w` by `h`. `slots` marks the
/// cells that are an empty slot for the next run: they never count toward the score,
/// take a narrow column beside pictures, and a short row on their own.
fn plan_with_cols(w: f32, h: f32, aspects: &[f32], slots: &[bool], cols: usize) -> GridPlan {
    let n = aspects.len();
    let cols = cols.clamp(1, n.max(1));
    let rows = n.div_ceil(cols).max(1);
    let slot = |i: usize| slots.get(i).copied().unwrap_or(false);
    let row_of = |i: usize| i / cols;
    let only_slots = |r: usize| (r * cols..((r + 1) * cols).min(n)).all(slot);
    let slot_rows = (0..rows).filter(|r| only_slots(*r)).count();
    let full_rows = rows - slot_rows;
    let frames_h = (h - GRID_ROW_GAP * (rows as f32 - 1.0) - GRID_CAPTION_H * rows as f32).max(0.0);
    let (row_h, slot_row_h) = if full_rows == 0 {
        let each = frames_h / rows as f32;
        (each, each)
    } else {
        let slot_h = GRID_SLOT_ROW_H.min(frames_h / rows as f32);
        ((frames_h - slot_h * slot_rows as f32) / full_rows as f32, slot_h)
    };
    let uniform = ((w - GRID_COL_GAP * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    let mut cells = Vec::with_capacity(n);
    for i in 0..n {
        let r = row_of(i);
        let in_row: Vec<usize> = (r * cols..((r + 1) * cols).min(n)).collect();
        let slots_here = in_row.iter().filter(|j| slot(**j)).count();
        let real_here = in_row.len() - slots_here;
        // An empty slot beside pictures stays narrow, so the pictures get the width.
        let cell_w = if slots_here > 0 && real_here > 0 {
            let slot_w = GRID_SLOT_W.min(uniform);
            if slot(i) {
                slot_w
            } else {
                ((w - GRID_COL_GAP * (in_row.len() as f32 - 1.0) - slot_w * slots_here as f32)
                    / real_here as f32)
                    .max(1.0)
            }
        } else {
            uniform
        };
        let avail_h = if only_slots(r) { slot_row_h } else { row_h };
        cells.push(GridCell {
            row: r,
            cell_w: cell_w.floor(),
            frame: fit(aspects[i], cell_w, avail_h.max(1.0)),
        });
    }
    let shelves: Vec<f32> = (0..rows)
        .map(|r| {
            cells
                .iter()
                .filter(|c| c.row == r)
                .fold(0.0f32, |m, c| m.max(c.frame.1))
        })
        .collect();
    let all_slots = (0..n).all(slot);
    let too_short = (0..rows).any(|r| !only_slots(r) && row_h < GRID_MIN_FRAME_H);
    let score = if too_short {
        0.0
    } else {
        cells
            .iter()
            .enumerate()
            .filter(|(i, _)| all_slots || !slot(*i))
            .map(|(_, c)| c.frame.0 * c.frame.1)
            .sum()
    };
    GridPlan {
        cols,
        rows,
        cells,
        shelves,
        score,
    }
}

/// The column count that shows the pictures largest in `w` by `h`. One row wins ties,
/// so wide windows keep a comparison on one line; a grid has to be clearly larger. With
/// `prev`, the current count stays unless another is clearly better, so a small resize
/// never flips the layout back and forth.
pub fn plan_grid(w: f32, h: f32, aspects: &[f32], slots: &[bool], prev: Option<usize>) -> GridPlan {
    let n = aspects.len().max(1);
    let mut best = plan_with_cols(w, h, aspects, slots, n);
    for cols in (1..n).rev() {
        let p = plan_with_cols(w, h, aspects, slots, cols);
        if p.score > best.score * 1.04 {
            best = p;
        }
    }
    if let Some(prev) = prev.filter(|c| (1..=n).contains(c) && *c != best.cols) {
        let kept = plan_with_cols(w, h, aspects, slots, prev);
        if kept.score > 0.0 && kept.score >= best.score * 0.94 {
            return kept;
        }
    }
    best
}

thread_local! {
    /// The comparison grid's last column count, per cell count, for [`plan_grid`]'s
    /// hysteresis.
    static GRID_COLS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// What a comparison cell shows: the live run, a take, a queued run or the empty slot.
fn cell_media(
    s: &StudioApp,
    t: &StudioTheme,
    i: usize,
    cell: &SideCell<'_>,
    label: &str,
    frame_w: f32,
) -> El {
    let live_anim = s.background_animations_active();
    match (cell.job, cell.take) {
        (Some((job, true)), take) => {
            let frac = live_frac(s);
            let (step, max) = match &s.run_phase {
                ActiveRunPhase::Running {
                    step, max_steps, ..
                } => (*step, *max_steps),
                _ => (0, 0),
            };
            // Until a step frame arrives, the cell keeps what it showed before the run
            // (its newest take, else the source being worked on) with nothing over it;
            // with neither, the quiet developing field.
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
                .label(format!("{label} making, step {step} of {max}"))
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
                    m = m.child(
                        el().pin(None, Some(10.0), Some(10.0), None)
                            .child(ui::media_badge(job.action.running_label(), None, t)),
                    );
                }
            }
            // The one cue on the picture: a thin line along its bottom edge, so the
            // working cell is clear among the others.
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
                .help("Press to select, double press to open it large".to_string())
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
        (None, None) => {
            // The slot the next run fills: as quiet and as small as it can be while
            // still saying what goes there.
            let roomy = frame_w >= 200.0;
            let mut slot = col()
                .key(format!("sbs-empty-{i}"))
                .label(format!("{label}: nothing yet"))
                .w_full()
                .h_full()
                .fill(t.p.raised)
                .center()
                .gap(8.0)
                .px(10.0)
                .child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .child(crate::dither::well(t, crate::dither::Look::Pool, false)),
                )
                .child(
                    text(if roomy { "Nothing from this one yet" } else { "Nothing yet" })
                        .font(Type::LABEL)
                        .color(t.p.muted)
                        .truncate(),
                );
            slot = slot.child(if roomy {
                row()
                    .gap(6.0)
                    .center_y()
                    .child(ui::keycap("mod+enter", t))
                    .child(text("to make it").font(Type::SMALL).color(t.p.faint))
            } else {
                row().child(ui::keycap("mod+enter", t))
            });
            slot
        }
    }
}

/// The side by side stage: each workflow's newest take for this prompt, named
/// underneath, in a grid fitted to the stage. The grid picks its column count from the
/// room left after the panel, the take bar and the strip, and the pictures' shapes, so
/// four takes in a tall window stand two by two and a wide window keeps them on one
/// row. A press on a name switches to that workflow, keeping the prompt.
pub fn side_by_side(s: &StudioApp, t: &StudioTheme) -> El {
    let cells = side_cells(s);
    let active = s.active_workflow().map(|w| w.name.clone());
    let selected = focus_take(s).map(|r| r.id.clone());
    let content_w =
        rune::memo::window_layout_with("studio-app-mode", |[_, _, w, _]| w).unwrap_or(1440.0);
    let side_pad = if content_w >= 760.0 { 28.0 } else { 16.0 };
    let names: Vec<String> = s.workflows.iter().map(|w| w.name.clone()).collect();

    const GRID_PAD_TOP: f32 = 4.0;
    const GRID_PAD_BOTTOM: f32 = 8.0;
    let aspects: Vec<f32> = cells
        .iter()
        .map(|c| c.take.map(aspect_of).unwrap_or_else(|| crate::viewer::run_aspect(s)))
        .collect();
    let slots: Vec<bool> = cells
        .iter()
        .map(|c| c.take.is_none() && c.job.is_none())
        .collect();
    // The grid area measured last layout, whole pixels so sub-pixel jitter never re-runs
    // the view. The area's size never depends on what is in it, so the plan cannot feed
    // back into its own measurement. Before the first layout, guess a stage.
    let area = rune::memo::layout_with("create-sbs", |[_, _, w, h]| (w.round(), h.round()));
    let stage_w = area.map(|(w, _)| w).unwrap_or(content_w * 0.6);
    let (w, h) = area.unwrap_or((stage_w, 560.0));
    let inner_w = (w - 2.0 * side_pad).max(40.0);
    let inner_h = (h - GRID_PAD_TOP - GRID_PAD_BOTTOM).max(40.0);
    let n = cells.len();
    let prev = GRID_COLS.with(|c| {
        let (count, cols) = c.get();
        (count == n).then_some(cols)
    });
    let plan = plan_grid(inner_w, inner_h, &aspects, &slots, prev);
    GRID_COLS.with(|c| c.set((n, plan.cols)));

    let mut rows: Vec<El> = (0..plan.rows)
        .map(|r| row().key(format!("sbs-row-{r}")).gap(GRID_COL_GAP).items_start())
        .collect();
    for (i, cell) in cells.iter().enumerate() {
        let gc = plan.cells[i];
        let is_active = active.as_deref() == Some(cell.workflow.as_str());
        let is_selected = cell.take.is_some_and(|r| Some(&r.id) == selected.as_ref());
        let label = crate::composer::quick_label(&cell.workflow, &names);
        let media = cell_media(s, t, i, cell, &label, gc.frame.0);

        // Each picture keeps its own shape in its cell, so a square take beside a
        // portrait one reads as what each workflow made, with no bars.
        let mut frame = el()
            .size(gc.frame.0, gc.frame.1)
            .radius(StudioTheme::R_LG)
            .clip_rounded(StudioTheme::R_LG)
            .fill(t.p.well)
            .child(media);
        if let Some(r) = cell.take.filter(|_| is_selected) {
            // The selected cell lends its picture to the viewer, so opening and closing
            // it flies the picture between the two.
            frame = frame
                .matched_if(
                    !s.viewer_fullscreen && cell.job.is_none_or(|(_, live)| !live),
                    format!("art-{}", r.id),
                )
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
        // Pictures in a row stand on one shelf, so each name sits right under its
        // picture and the names line up.
        let shelf = plan.shelves[gc.row];
        let frame = col()
            .w_full()
            .h(shelf)
            .justify_end()
            .items_center()
            .child(frame);

        let workflow_id = s
            .workflows
            .iter()
            .find(|w| w.name == cell.workflow)
            .map(|w| w.id.clone());
        let meta = match (cell.take, is_active) {
            (Some(r), _) => meta_line(r),
            (None, true) if cell.job.is_none() => "Next run".to_string(),
            _ => String::new(),
        };
        let mut name = row()
            .key(format!("sbs-use-{i}"))
            .role("button")
            .label(if is_active {
                format!("{label}, used by the next run")
            } else {
                format!("Use {label}")
            })
            .h(28.0)
            .px(8.0)
            .gap(6.0)
            .radius(StudioTheme::R_SM)
            .center_y()
            .min_w(0.0)
            .max_w(gc.cell_w)
            .shrink();
        if is_active {
            name = name
                .fill(t.p.accent_bg)
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text));
        }
        name = name.child(
            text(label.clone())
                .font(Type::LABEL)
                .color(if is_active {
                    t.p.accent_text
                } else if is_selected {
                    t.p.ink
                } else {
                    t.p.muted
                })
                .truncate(),
        );
        if let Some(id) = workflow_id.filter(|_| !is_active) {
            name = name
                .help(format!("Switch to {label}, keeping the prompt"))
                .cursor(Cursor::Pointer)
                .hover(t.p.hover)
                .focusable(true)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_press(move |s: &mut StudioApp| {
                    s.pick_workflow(&id);
                });
        } else if is_active {
            name = name.help("The workflow the next run uses".to_string());
        }
        let caption = col()
            .w_full()
            .h(GRID_CAPTION_H)
            .pt(6.0)
            .gap(2.0)
            .items_center()
            .child(name)
            .child(text(meta).font(Type::NUM).color(t.p.faint).truncate());

        let r = gc.row;
        rows[r] = std::mem::replace(&mut rows[r], el()).child(
            col()
                .key(format!("sbs-cell-{i}"))
                .w(gc.cell_w)
                .min_w(0.0)
                .child(frame)
                .child(caption),
        );
    }
    let mut grid = col()
        .key("create-sbs")
        .role("group")
        .label("Side by side")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(side_pad)
        .pt(GRID_PAD_TOP)
        .pb(GRID_PAD_BOTTOM)
        .gap(GRID_ROW_GAP)
        .center();
    for r in rows {
        grid = grid.child(r);
    }

    col()
        .key("create-sbs-stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(view_controls(s, t, cells.len(), stage_w, side_pad))
        .child(grid)
}

/// The row over the comparison: how many workflows, the run's progress, Compare or
/// Single, and the panel. Labelled while there is room, icons with tooltips when tight.
fn view_controls(s: &StudioApp, t: &StudioTheme, count: usize, width: f32, side_pad: f32) -> El {
    let labelled = width >= 620.0;
    let docked = !s.viewer_fullscreen && crate::panel::panel_open(s, crate::viewer::Host::Feed);
    let view_keys = crate::shortcuts::format_chord("mod+shift+g");
    let panel_tip = format!(
        "{} the panel ({})",
        if docked { "Hide" } else { "Show" },
        crate::shortcuts::format_chord("mod+.")
    );
    let mut lead = row().gap(10.0).center_y().min_w(0.0).child(
        text(match count {
            1 => "1 workflow".to_string(),
            n => format!("{n} workflows"),
        })
        .font(Type::NUM)
        .color(t.p.muted),
    );
    if matches!(s.run_phase, ActiveRunPhase::Running { .. }) {
        lead = lead.child(
            row()
                .gap(6.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text))
                .child(ui::progress(live_frac(s), 72.0, t)),
        );
    }
    let view = if labelled {
        ui::segmented_options(
            &["Compare", "Single"],
            &[&icons::COMPARE, &icons::IMAGE],
            None,
            0,
            t,
            |s: &mut StudioApp, i| s.single_view = i == 1,
        )
        .w(200.0)
        .help(format!("Compare workflows, or one large picture  {view_keys}"))
        .key("sbs-view-switch")
    } else {
        row()
            .key("sbs-view-switch")
            .gap(2.0)
            .child(
                ui::icon_button(&icons::COMPARE, "Compare", true, false, t, |s: &mut StudioApp| {
                    s.single_view = false
                })
                .help(format!("Compare, each workflow's newest take  {view_keys}")),
            )
            .child(
                ui::icon_button(&icons::IMAGE, "Single", false, false, t, |s: &mut StudioApp| {
                    s.single_view = true
                })
                .key("sbs-view-single")
                .help(format!("Single, one large picture  {view_keys}")),
            )
    };
    let toggle = |s: &mut StudioApp| crate::panel::toggle_panel(s, crate::viewer::Host::Feed);
    let panel = if labelled {
        ui::button_icon(
            &icons::SIDEBAR,
            if docked { "Hide panel" } else { "Show panel" },
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            false,
            t,
            toggle,
        )
        .help(panel_tip)
    } else {
        ui::icon_button(&icons::SIDEBAR, &panel_tip, docked, false, t, toggle)
    }
    .key("panel-toggle");
    row()
        .key("sbs-controls")
        .w_full()
        .h(48.0)
        .px(side_pad)
        .pt(6.0)
        .gap(10.0)
        .center_y()
        .child(lead)
        .child(spacer())
        .child(view)
        .child(panel)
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

    const P: f32 = 1664.0 / 2432.0;
    const L: f32 = 2496.0 / 1680.0;

    fn fits(plan: &GridPlan, w: f32, h: f32) {
        for r in 0..plan.rows {
            let cells: Vec<_> = plan.cells.iter().filter(|c| c.row == r).collect();
            let row_w: f32 = cells.iter().map(|c| c.cell_w).sum::<f32>()
                + GRID_COL_GAP * (cells.len() as f32 - 1.0);
            assert!(row_w <= w + 0.5, "row {r} is {row_w} wide in {w}: {plan:?}");
            for c in cells {
                assert!(c.frame.0 <= c.cell_w + 0.5, "picture wider than its cell: {plan:?}");
            }
        }
        let tall: f32 = plan.shelves.iter().sum::<f32>()
            + GRID_CAPTION_H * plan.rows as f32
            + GRID_ROW_GAP * (plan.rows as f32 - 1.0);
        assert!(tall <= h + 0.5, "grid is {tall} tall in {h}: {plan:?}");
    }

    #[test]
    fn four_cells_in_a_tall_stage_stand_two_by_two_and_large() {
        // The reported profile: the stage left beside the open panel at 1220 by 1390.
        let (w, h) = (830.0, 1080.0);
        let aspects = [P, L, P, 0.78];
        let slots = [false, false, false, true];
        let plan = plan_grid(w, h, &aspects, &slots, None);
        assert_eq!((plan.cols, plan.rows), (2, 2), "{plan:?}");
        fits(&plan, w, h);
        let one_row = plan_with_cols(w, h, &aspects, &slots, 4);
        assert!(plan.score > one_row.score * 1.5, "{plan:?} vs {one_row:?}");
        // Each portrait is half again as tall as it would be four across.
        assert!(plan.cells[0].frame.1 >= 1.5 * one_row.cells[0].frame.1, "{plan:?} vs {one_row:?}");
    }

    #[test]
    fn a_wide_stage_keeps_the_comparison_on_one_row() {
        let (w, h) = (1180.0, 440.0);
        let plan = plan_grid(w, h, &[P, P, P, P], &[false; 4], None);
        assert_eq!(plan.rows, 1, "{plan:?}");
        fits(&plan, w, h);
    }

    #[test]
    fn one_to_four_mixed_cells_always_fit_their_stage() {
        let shapes = [P, L, 1.0, 16.0 / 9.0];
        for n in 1..=4 {
            for (w, h) in [(830.0, 1080.0), (760.0, 520.0), (330.0, 300.0), (1180.0, 440.0), (400.0, 900.0)] {
                for slot_at in [None, Some(n - 1), Some(0)] {
                    let aspects: Vec<f32> = (0..n).map(|i| shapes[(i + n) % 4]).collect();
                    let slots: Vec<bool> = (0..n).map(|i| Some(i) == slot_at).collect();
                    let plan = plan_grid(w, h, &aspects, &slots, None);
                    assert_eq!(plan.cells.len(), n);
                    assert!(plan.cols * plan.rows >= n);
                    fits(&plan, w, h);
                    for (i, c) in plan.cells.iter().enumerate() {
                        let a = c.frame.0 / c.frame.1;
                        assert!((a - aspects[i]).abs() / aspects[i] < 0.05, "aspect {i} lost: {plan:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn one_take_fills_the_stage() {
        let plan = plan_grid(830.0, 1080.0, &[P], &[false], None);
        assert_eq!(plan.cols, 1);
        assert!(plan.cells[0].frame.1 >= 1080.0 - GRID_CAPTION_H - 1.0, "{plan:?}");
    }

    #[test]
    fn an_empty_slot_stays_narrow_beside_pictures() {
        let plan = plan_grid(1180.0, 440.0, &[P, P, 0.78], &[false, false, true], None);
        assert!(plan.cells[2].cell_w <= GRID_SLOT_W, "{plan:?}");
        assert!(plan.cells[0].cell_w > GRID_SLOT_W, "{plan:?}");
        // The slot never makes the pictures smaller than they would be without it.
        let alone = plan_grid(1180.0 - GRID_SLOT_W - GRID_COL_GAP, 440.0, &[P, P], &[false, false], None);
        assert!(plan.score >= alone.score * 0.99, "{plan:?} vs {alone:?}");
    }

    #[test]
    fn small_resizes_never_flip_the_column_count() {
        let aspects = [P, L, P, 0.78];
        let slots = [false, false, false, true];
        let mut prev = None;
        let mut flips = 0;
        let mut last = 0;
        // Sweep the height down and back up a pixel at a time: each count change must
        // stick, so the sweep flips at most once each way.
        let heights: Vec<f32> = (300..1100).chain((300..1100).rev()).map(|h| h as f32).collect();
        for h in heights {
            let plan = plan_grid(830.0, h, &aspects, &slots, prev);
            if last != 0 && plan.cols != last {
                flips += 1;
            }
            last = plan.cols;
            prev = Some(plan.cols);
            // The same size planned again gives the same answer.
            assert_eq!(plan_grid(830.0, h, &aspects, &slots, prev).cols, plan.cols);
        }
        assert!(flips <= 4, "{flips} flips");
    }

    #[test]
    fn an_empty_prompt_has_an_empty_subject() {
        let known = comfy_core::prompt_head::KnownHeads::default();
        assert!(subject_key("   ", &known).is_empty());
    }
}
