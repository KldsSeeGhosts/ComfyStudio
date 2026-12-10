use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{ActionKind, GenerationResult};
use comfy_core::workflows::{negative_prompt_text, prompt_text, take_params};
use rune::{
    El, Icon, ScrollSpec, SurfaceFit, TextStyle, Transition, Tx, col, el, icon, memo, row, spacer,
    text,
};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: icons::EXPAND.name,
    view: icons::EXPAND.view,
    body: icons::EXPAND.body,
};

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if !s.viewer_fullscreen {
        s.viewer_fullscreen = true;
        s.tile_menu = None;
        s.project_open = false;
        s.project_rename = None;
        s.queue_popover_open = false;
        s.generate_menu_open = false;
        s.open_chip = None;
        s.open_select = None;
        s.sidebar.set_open(false);
        if let Some(id) = s.selected_result_id.clone().filter(|id| {
            s.results
                .iter()
                .any(|r| &r.id == id && r.media == comfy_core::types::MediaKind::Video)
        }) {
            s.clip_hover(&id, true, s.reduced_motion.get())
        }
        // The panel shows the settings of the take on screen.
        s.viewer_panel = None;
        if let Some(id) = shown(s).res.map(|r| r.id.clone()) {
            s.viewer_shows_take(&id);
        }
        // Drop focus from the prompt field so Esc and the arrow keys reach the viewer.
        // The viewer opens over the window as it is: no native full screen, which on a Mac
        // is a slow switch to another space for what should be one tap.
        tx.blur();
        tx.animated();
    }
}

/// Open (or keep open) the docked panel on Make with the caret in the prompt.
/// This is what `/` and the prompt button do in the viewer: they never close
/// the panel and never bring back the old floating prompt pill over the picture.
pub fn show_prompt_panel(s: &mut StudioApp, tx: &mut Tx) {
    if s.can_open_tune_drawer() {
        s.panel_viewer = true;
        s.panel_details = false;
        s.save_settings();
        s.focus_composer = true;
    }
    tx.animated();
}

/// Whether the prompt is showing inside the full screen viewer rather than on
/// the page: only ever in the docked panel now.
pub fn prompt_in_viewer(s: &StudioApp) -> bool {
    s.viewer_fullscreen
        && s.can_open_tune_drawer()
        && crate::panel::panel_open(s, Host::Viewer)
}

/// Prefetch the selected take's immediate neighbours (brief H4, depth 1: a 4096
/// decode measured 242 ms, over the 60 ms depth-2 bar). They decode ahead of the
/// next step instead of after it, at lower fetch priority than the selected take.
pub fn prefetch_neighbours(s: &mut StudioApp) {
    let Some(id) = s.selected_result_id.clone() else {
        return;
    };
    let indices = s.shown_indices();
    let Some(pos) = visible_position(s, &indices, &id) else {
        return;
    };
    for step in [-1isize, 1] {
        let at = pos as isize + step;
        if at < 0 || at as usize >= indices.len() {
            continue;
        }
        let r = &s.results[indices[at as usize]];
        if r.animated || s.missing_files.contains(&r.id) || s.result_images.contains_key(&r.id) {
            continue;
        }
        s.ensure_result_asset_loaded(&r.id.clone());
    }
}

pub fn step_fullscreen_result(s: &mut StudioApp, delta: isize) {
    let visible = visible_results(s);
    if visible.is_empty() {
        return;
    }
    let current_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| visible.iter().position(|r| &r.id == rid))
        .unwrap_or(0);
    let next_idx = (current_idx as isize + delta).clamp(0, visible.len() as isize - 1) as usize;
    if let Some(res) = visible.get(next_idx) {
        let id = res.id.clone();
        view_take(s, &id);
    }
}

/// Select a take by hand; in the viewer the panel follows it.
pub fn view_take(s: &mut StudioApp, id: &str) {
    s.select_result(id);
    if s.viewer_fullscreen {
        s.viewer_shows_take(id);
    }
}

/// The Latest button: show the newest take, and in the viewer load it into the panel.
/// New takes arriving on their own leave the panel alone.
pub fn jump_to_latest(s: &mut StudioApp) {
    show_latest(s);
    if s.viewer_fullscreen
        && let Some(id) = s.selected_result_id.clone()
    {
        s.viewer_shows_take(&id);
    }
}
/// Show the newest take and keep following new ones.
pub fn show_latest(s: &mut StudioApp) {
    if let Some(id) = visible_results(s).first().map(|r| r.id.clone()) {
        s.select_result(&id);
    }
    s.follow_latest = true;
}

fn visible_results(s: &StudioApp) -> Vec<&GenerationResult> {
    // Brief H2: cached indices, no per-call filter over every take.
    s.shown_indices()
        .iter()
        .map(|i| s.results[*i].as_ref())
        .collect()
}

/// Position of `id` within the visible list, by results index plus binary search
/// (visible indices stay in results order). None when the take is not visible.
pub fn visible_position(s: &StudioApp, indices: &[usize], id: &str) -> Option<usize> {
    let at = s.result_index(id)?;
    indices.binary_search(&at).ok()
}

/// What the viewer shows: the selected picture, or while following, the newest one that
/// has loaded (the last stays up until the next is ready), or the run's step preview.
pub struct Shown<'a> {
    pub visible: Vec<&'a GenerationResult>,
    pub selected_idx: Option<usize>,
    pub res: Option<&'a GenerationResult>,
    pub idx: Option<usize>,
    pub img: Option<&'a rune::Image>,
    /// The picture is the running job's step preview.
    pub live: bool,
}

pub fn shown(s: &StudioApp) -> Shown<'_> {
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let indices = s.shown_indices();
    let visible: Vec<&GenerationResult> =
        indices.iter().map(|i| s.results[*i].as_ref()).collect();
    let selected_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| visible_position(s, &indices, rid))
        .or_else(|| (!visible.is_empty()).then_some(0));
    let selected_res = selected_idx.and_then(|i| visible.get(i).copied());
    let loaded = |r: &GenerationResult| take_ready(s, r);
    // With preview on, a followed run shows its step frames. With it off, or until the
    // first frame lands, the last finished picture stays up until the next one has loaded.
    // Generate forever always has a run going, so its step frames would hold the view on
    // the next picture and each finished one would flash past. While it is on, the view
    // follows finished pictures (and their details) and the step pill tracks the run;
    // step frames show only until there is a finished picture to show.
    let forever_has_picture = s.auto_queue && visible.iter().any(|r| loaded(r));
    let live = (is_running && s.follow_latest && s.live_preview && !forever_has_picture)
        .then_some(s.live_preview_image.as_ref())
        .flatten();
    let res = selected_res
        .filter(|r| !s.follow_latest || loaded(r))
        .or_else(|| {
            s.follow_latest
                .then(|| visible.iter().copied().find(|r| loaded(r)))
                .flatten()
        })
        .or(selected_res);
    let idx = res.and_then(|r| visible_position(s, &indices, &r.id));
    let img = live.or_else(|| res.and_then(|r| s.result_images.get(&r.id)));
    Shown {
        selected_idx,
        res,
        idx,
        img,
        live: live.is_some(),
        visible,
    }
}

/// Whether a take has art to show right now: a decoded still, or for a clip
/// its downloaded file or a demo frame. This one test is what [`shown`]'s
/// fallback, the stage's Ready state and the live-preview holdback all read,
/// so an animated take with nothing to show is never treated as loaded.
pub fn take_ready(s: &StudioApp, r: &GenerationResult) -> bool {
    s.result_images.contains_key(&r.id)
        || (r.animated
            && (s.clip_paths.contains_key(&r.id) || s.demo_frames.contains_key(&r.id)))
}

/// Which host draws the stage (brief 3.1): one stage builder serves all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Single,
    Viewer,
    Feed,
}

/// The one stage decision (brief 6.1), shared by Single, Viewer and the feed tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageState {
    Ready,
    Developing,
    Starting,
    NoPreviews,
    PreviewsOff,
    Loading,
    Offline,
    Connecting,
    Failed,
    Missing,
    RunFailed,
    Empty,
}

impl StageState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "stage-ready",
            Self::Developing => "stage-developing",
            Self::Starting => "stage-starting",
            Self::NoPreviews => "stage-no-preview",
            Self::PreviewsOff => "stage-previews-off",
            Self::Loading => "stage-loading",
            Self::Offline => "stage-offline",
            Self::Connecting => "stage-connecting",
            Self::Failed => "stage-failed",
            Self::Missing => "stage-missing",
            Self::RunFailed => "stage-run-failed",
            Self::Empty => "stage-empty",
        }
    }
}

/// Decide what the stage shows. Offline never reads as loading: with no client no
/// fetch can start, so an uncached picture offline is Offline, full stop.
pub fn stage_state(s: &StudioApp, host: Host) -> StageState {
    let sh = shown(s);
    stage_state_for(s, host, &sh)
}

/// [`stage_state`] over a [`Shown`] the caller already computed, so one
/// frame does not collect the visible takes twice.
fn stage_state_for(s: &StudioApp, _host: Host, sh: &Shown<'_>) -> StageState {
    if sh.live {
        return StageState::Developing;
    }
    if let ActiveRunPhase::Running {
        step, started_at, ..
    } = &s.run_phase
        && s.follow_latest
    {
        if !s.live_preview {
            return StageState::PreviewsOff;
        }
        if *step >= 1 && *started_at > 0.0 && s.clock - *started_at > 3.0 {
            return StageState::NoPreviews;
        }
        return StageState::Starting;
    }
    if s.follow_latest && matches!(s.run_phase, ActiveRunPhase::Failed { .. }) {
        return StageState::RunFailed;
    }
    let Some(r) = sh.res else {
        return StageState::Empty;
    };
    if s.missing_files.contains(&r.id) {
        return StageState::Missing;
    }
    if sh.img.is_some() || take_ready(s, r) {
        return StageState::Ready;
    }
    // Connection before Loading: offline, the disk lookup shares
    // `fetching_assets` with network fetches, and a miss there is Offline
    // before, during and after the lookup, never a Loading flash.
    if s.connection == comfy_core::types::ConnectionState::Connecting {
        return StageState::Connecting;
    }
    if !s.demo_mode && s.connection != comfy_core::types::ConnectionState::Connected {
        return StageState::Offline;
    }
    if s.fetching_assets.contains(&r.id) {
        return StageState::Loading;
    }
    if let Some((tries, _)) = s.asset_retry.get(&r.id)
        && (*tries >= 5 || (*tries >= 1 && !s.follow_latest))
    {
        return StageState::Failed;
    }
    StageState::Loading
}

/// The aspect of what [`shown`] picked, from the picture once loaded, else its recorded size.
pub fn shown_aspect(sh: &Shown<'_>) -> Option<f32> {
    sh.img
        .and_then(|img| img.size())
        .filter(|[w, h]| *w > 0 && *h > 0)
        .map(|[w, h]| w as f32 / h as f32)
        .or_else(|| {
            sh.res
                .and_then(|r| r.dimensions)
                .filter(|d| d.width > 0 && d.height > 0)
                .map(|d| d.width as f32 / d.height as f32)
        })
}

fn run_aspect(s: &StudioApp) -> f32 {
    if let Some(wf) = s.active_workflow() {
        let controls = s.controls(wf);
        let num = |key: &str| {
            controls
                .iter()
                .find(|c| c.key == key)
                .and_then(|c| c.value.as_u64())
        };
        if let (Some(w), Some(h)) = (num("width"), num("height"))
            && w > 0
            && h > 0
        {
            return w as f32 / h as f32;
        }
    }
    1.0
}

fn stage_a11y_label(_s: &StudioApp, state: StageState, sh: &Shown<'_>) -> String {
    let total = sh.visible.len();
    let pos = sh.idx.or(sh.selected_idx).map_or(0, |i| i + 1);
    let what = match state {
        StageState::Offline => "offline, loads when ComfyUI is back".to_string(),
        StageState::Missing => "file missing on the server".to_string(),
        StageState::Failed => "could not load".to_string(),
        StageState::Loading => "loading".to_string(),
        StageState::Empty => "no picture yet".to_string(),
        StageState::Developing | StageState::Starting | StageState::NoPreviews | StageState::PreviewsOff => {
            "developing".to_string()
        }
        StageState::RunFailed => "run failed".to_string(),
        StageState::Connecting => "connecting".to_string(),
        StageState::Ready => sh
            .res
            .map(|r| {
                if r.title.trim().is_empty() {
                    r.id.clone()
                } else {
                    r.title.clone()
                }
            })
            .unwrap_or_default(),
    };
    if total == 0 {
        what
    } else {
        format!("Picture {pos} of {total}, {what}")
    }
}

/// The shared stage picture for Single and Viewer (brief 6): the decided state, drawn
/// at the take's recorded aspect so stepping never jumps the layout. The wrapper
/// carries the state key; the picture inside keeps its historic artwork key.
pub fn build_stage_picture(s: &StudioApp, t: &StudioTheme, host: Host) -> El {
    let sh = shown(s);
    build_stage_picture_with(s, t, host, &sh)
}

fn build_stage_picture_with(
    s: &StudioApp,
    t: &StudioTheme,
    host: Host,
    sh: &Shown<'_>,
) -> El {
    let state = stage_state_for(s, host, sh);
    let aspect = shown_aspect(&sh).unwrap_or(1.0);
    let art_key = if host == Host::Viewer {
        "fullscreen-artwork"
    } else {
        "single-artwork"
    };
    let pic_prefix = if host == Host::Viewer {
        "viewer-pic"
    } else {
        "single-pic"
    };
    let label = stage_a11y_label(s, state, &sh);
    let reduced = s.reduced_motion.get();

    let picture = |img: &rune::Image, id_key: String, dimmed: bool, live_step: Option<(u32, u32)>| {
        let mut frame = el();
        if !sh.live && !dimmed {
            if let Some(r) = sh.res {
                frame = frame.matched(format!("art-{}", r.id));
            }
        }
        let mut pic = el()
            .key(id_key)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(img.pixels(), SurfaceFit::Fit);
        if dimmed {
            pic = pic.opacity(0.35);
        }
        if !reduced {
            let fade =
                rune::SpringPair::new(rune::tok::motion::DRIFT, rune::tok::motion::DRIFT);
            pic = pic.transition(Transition::opacity().springs(fade));
        }
        frame = frame
            .key(art_key)
            .aspect_fit(aspect)
            .radius(StudioTheme::R_MD)
            .clip_rounded(StudioTheme::R_MD)
            .fill(t.p.well)
            .box_shadow(t.large_shadow())
            .child(pic);
        if let Some((step, max)) = live_step {
            let frac = if max > 0 {
                (step as f32 / max as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            frame = frame.child(
                row()
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(3.0)
                    .fill(t.p.shadow.alpha(0.4))
                    .child(el().grow(frac.max(0.001)).h_full().fill(t.p.media_progress))
                    .child(spacer().grow((1.0 - frac).max(0.001))),
            );
            if host == Host::Single {
                frame = frame.child(
                    el()
                        .pin(Some(0.0), Some(8.0), Some(0.0), None)
                        .w_full()
                        .center()
                        .child(ui::media_badge(
                            &if max > 0 {
                                format!("{step} / {max}")
                            } else {
                                "Developing".into()
                            },
                            Some(t.p.live),
                            t,
                        )),
                );
            }
        }
        frame
    };

    let inner: El = match state {
        StageState::Ready | StageState::Developing => {
            let step = match &s.run_phase {
                ActiveRunPhase::Running {
                    step, max_steps, ..
                } => Some((*step, *max_steps)),
                _ => None,
            };
            if let Some(r) = sh.res.filter(|r| {
                r.animated
                    && !sh.live
                    && (s.clip_paths.contains_key(&r.id) || s.demo_frames.contains_key(&r.id))
            }) {
                crate::compare::media(s, r, t, SurfaceFit::Fit)
                    .matched(format!("art-{}", r.id))
                    .key(art_key)
                    .aspect_fit(aspect)
                    .radius(StudioTheme::R_MD)
                    .clip_rounded(StudioTheme::R_MD)
            } else if let Some(img) = sh.img {
                let id_key = if sh.live {
                    format!("{pic_prefix}-live")
                } else {
                    format!("{pic_prefix}-{}", sh.res.map_or("none", |r| r.id.as_str()))
                };
                picture(
                    img,
                    id_key,
                    false,
                    if state == StageState::Developing && !s.inspect { step } else { None },
                )
            } else {
                el().key(art_key).size(1.0, 1.0).fill(t.p.well)
            }
        }
        StageState::Starting
        | StageState::NoPreviews
        | StageState::PreviewsOff
        | StageState::RunFailed => {
            let raspect = run_aspect(s);
            let (step, max) = match &s.run_phase {
                ActiveRunPhase::Running {
                    step, max_steps, ..
                } => (*step, *max_steps),
                _ => (0, 0),
            };
            let step_label = if max > 0 {
                format!("Step {step} / {max}")
            } else {
                "Developing".to_string()
            };
            let mut plate = col().center().gap(6.0);
            let (heading, reason): (String, Option<String>) = match state {
                StageState::Starting => ("Starting".into(), Some(step_label.clone())),
                StageState::NoPreviews => {
                    (step_label.clone(), Some("No step previews from the server".into()))
                }
                StageState::PreviewsOff => {
                    (step_label.clone(), Some("Step previews are off".into()))
                }
                _ => {
                    let msg = match &s.run_phase {
                        ActiveRunPhase::Failed { message } => message.clone(),
                        _ => s
                            .settled
                            .iter()
                            .find_map(|j| j.failure().map(|f| f.title.clone()))
                            .unwrap_or_else(|| "The run did not finish".into()),
                    };
                    ("Run failed".into(), Some(msg))
                }
            };
            if state == StageState::RunFailed {
                plate = plate.child(icon(&icons::ALERT, 20.0).color(t.p.glass_ink));
            }
            plate = plate
                .child(text(heading).font(Type::HEADING).color(t.p.glass_ink));
            if let Some(reason) = &reason {
                let mut rrow = row().center().gap(6.0).center_y();
                rrow = rrow.child(
                    text(reason.clone())
                        .font(Type::SMALL)
                        .color(t.p.glass_muted),
                );
                if state == StageState::PreviewsOff {
                    rrow = rrow.child(ui::keycap("p", t));
                }
                plate = plate.child(rrow);
            }
            if state == StageState::PreviewsOff {
                plate = plate.child(
                    ui::media_pill(
                        &icons::EYE,
                        "Turn on",
                        false,
                        false,
                        t,
                        |s: &mut StudioApp| s.live_preview = true,
                    )
                    .key("stage-previews-turn-on"),
                );
            }
            if state == StageState::RunFailed {
                plate = plate.child(
                    row()
                        .center()
                        .gap(6.0)
                        .child(
                            ui::media_pill(
                                &icons::INFO,
                                "Show details",
                                false,
                                false,
                                t,
                                |s: &mut StudioApp| {
                                    let detail = s
                                        .settled
                                        .iter()
                                        .find_map(|j| j.failure())
                                        .map(|f| {
                                            if f.hint.is_empty() {
                                                f.title.clone()
                                            } else {
                                                format!("{}. {}", f.title.trim_end_matches('.'), f.hint)
                                            }
                                        });
                                    match detail {
                                        Some(d) => s.status_banner = Some(d),
                                        None => {}
                                    }
                                },
                            )
                            .key("stage-run-failed-details"),
                        )
                        .child(
                            ui::media_pill(
                                &icons::SEND,
                                "Try again",
                                false,
                                false,
                                t,
                                |s: &mut StudioApp| s.generate(rune::scene_clock().now),
                            )
                            .key("stage-run-failed-retry"),
                        ),
                );
            }
            let plate = el()
                .radius(StudioTheme::R_MD)
                .fill(t.p.glass)
                .padding(16.0)
                .child(plate);
            let mut frame = el()
                .key(art_key)
                .aspect_fit(raspect)
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.well)
                .box_shadow(t.large_shadow());
            if let Some(img) = sh.img {
                frame = frame.child(
                    el()
                        .key(format!("{pic_prefix}-{}", sh.res.map_or("none", |r| r.id.as_str())))
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .opacity(0.35)
                        .pixels_fit(img.pixels(), SurfaceFit::Fit),
                );
            }
            frame.child(el().w_full().h_full().center().child(plate))
        }
        StageState::Loading
        | StageState::Offline
        | StageState::Connecting
        | StageState::Failed
        | StageState::Missing => {
            let (glyph, heading, reason): (&'static Icon, String, Option<String>) = match state {
                StageState::Loading => (&icons::IMAGE, "Loading picture".into(), None),
                StageState::Offline => (
                    &icons::SERVER,
                    "Offline".into(),
                    Some("This picture loads when ComfyUI is back.".into()),
                ),
                StageState::Connecting => (
                    &icons::SERVER,
                    format!("Connecting to {}", s.profile.name),
                    None,
                ),
                StageState::Failed => {
                    let tries = sh
                        .res
                        .and_then(|r| s.asset_retry.get(&r.id))
                        .map_or(0, |v| v.0);
                    (
                        &icons::ALERT,
                        "Couldn't load this picture".into(),
                        Some(if tries >= 5 {
                            "Timed out after 5 tries".into()
                        } else {
                            "The server could not send this picture".into()
                        }),
                    )
                }
                _ => (
                    &icons::ALERT,
                    "File missing on the server".into(),
                    Some("ComfyUI no longer has this file.".into()),
                ),
            };
            let mut body = col()
                .w_full()
                .h_full()
                .center()
                .gap(8.0)
                .child(icon(glyph, 20.0).color(t.p.faint))
                .child(text(heading).font(Type::HEADING).color(t.p.ink));
            if let Some(reason) = reason {
                body = body.child(text(reason).font(Type::SMALL).color(t.p.muted));
            }
            let rid = sh.res.map(|r| r.id.clone());
            match state {
                StageState::Offline => {
                    let verb = s.connect_verb();
                    body = body.child(
                        ui::button(
                            verb,
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            |s: &mut StudioApp| s.connect_action(),
                        )
                        .key("stage-connect"),
                    );
                }
                StageState::Failed => {
                    body = body.child(
                        ui::button(
                            "Try again",
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                if let Some(id) = &rid {
                                    s.asset_retry.remove(id);
                                    s.ensure_result_asset_loaded(id);
                                }
                            },
                        )
                        .key("stage-retry"),
                    );
                }
                StageState::Missing => {
                    body = body.child(
                        ui::button(
                            "Remove from project",
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                if let Some(id) = &rid {
                                    s.remove_local_take(id);
                                }
                            },
                        )
                        .key("stage-remove-missing"),
                    );
                }
                _ => {}
            }
            // A picture on its way shows the dither moving; offline it stands still.
            let look = match state {
                StageState::Loading | StageState::Connecting => Some(crate::dither::Look::Loading),
                StageState::Offline => Some(crate::dither::Look::Still),
                _ => None,
            };
            let mut well = el()
                .key(art_key)
                .aspect_fit(aspect)
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.well);
            if let Some(look) = look {
                let animate = if host == Host::Viewer {
                    s.animations_active() && s.compare_view.is_none() && !s.modal_open()
                } else {
                    s.background_animations_active()
                };
                well = well.child(crate::dither::well(t, look, animate));
            }
            well.child(body)
        }
        StageState::Empty => col()
            .key(art_key)
            .center()
            .gap(8.0)
            .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
            .child(
                text("Your next picture shows here")
                    .font(Type::HEADING)
                    .color(t.p.ink),
            )
            .child(
                text("Describe it in the panel, then press Generate.")
                    .font(Type::SMALL)
                    .color(t.p.muted),
            ),
    };

    let mut wrap = el()
        .key(state.key())
        .label(label)
        .w_full()
        .h_full()
        .center()
        .child(inner);
    if host == Host::Single {
        // Double-clicking the stage picture opens the viewer, as on a feed tile.
        wrap = wrap.on_double_press(open_fullscreen_viewer);
    }
    wrap
}

/// Toggle unobstructed inspection (brief 3.5). First time per session, say how to leave.
pub fn toggle_inspect(s: &mut StudioApp, tx: &mut Tx) {
    s.inspect = !s.inspect;
    if s.inspect && !s.inspect_toast_shown {
        s.inspect_toast_shown = true;
        s.push_toast(
            crate::state::NoticeTone::Info,
            "Press H to show the controls",
            None,
        );
        if let Some(toast) = s.toasts.last_mut() {
            toast.expires_at = Some(s.clock + 3.0);
        }
    }
    tx.animated();
}

/// Create's single view: one picture fills the page above the prompt bar and follows each
/// new one, as the full screen viewer does. The last picture stays up until the next has
/// loaded; with step previews on, a running picture develops in place.
pub fn build_single_stage(s: &StudioApp, t: &StudioTheme) -> El {
    let sh = shown(s);
    let aspect = shown_aspect(&sh).unwrap_or(1.0);
    let total = sh.visible.len();
    // Compact geometry (brief 3.2): side padding follows the content width C.
    // The 196 px composer clearance exists only while the floating prompt bar
    // is actually shown; the docked panel and inspection reclaim it.
    let panel_docked = !s.viewer_fullscreen && crate::panel::panel_open(s, Host::Single);
    // Content width C is the studio root rect itself (inside the rail or Mac
    // sidebar), the same read the panel width uses, so the two never disagree.
    let content_w =
        memo::window_layout_with("studio-app-mode", |[_, _, w, _]| w).unwrap_or(1440.0);
    let (pad_top, pad_bottom) = if s.inspect {
        (16.0, 16.0)
    } else if panel_docked {
        (56.0, 24.0)
    } else {
        (64.0, 196.0)
    };
    let side_pad = if !s.inspect && content_w >= 760.0 {
        56.0
    } else {
        16.0
    };
    // Wide: chevrons sit in the 56 px gutter beside the picture. Narrow:
    // they sit over the picture's edges, inset 12 from the picture itself
    // (the stage padding is the picture's edge when it fills the width).
    let chev_pin = if content_w >= 760.0 {
        16.0
    } else {
        side_pad + 12.0
    };
    let mut stage = col()
        .key("single-stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .center()
        .px(side_pad)
        .pt(pad_top)
        .pb(pad_bottom)
        // Pointer movement over the stage keeps the chevrons shown
        // (brief 3.4); poll commits once the idle threshold crosses.
        // Focus entering the stage does the same. A move while the pair
        // is already shown only re-stamps the deadline: it asks for no
        // view commit (`live_only`), so wiggling the pointer over a
        // still picture does not dirty every frame. A move while hidden
        // commits normally, which fades the pair back in.
        .on_pointer_move_local(|s: &mut StudioApp, _ev, tx| {
            let was_visible = s.chevrons_visible();
            s.stage_pointer_at = tx.clock();
            if was_visible {
                tx.live_only();
            }
        })
        .on_focus_within_change(|s: &mut StudioApp, focused, _| {
            if focused {
                s.stage_pointer_at = s.clock;
            }
        });

    let _ = aspect;
    stage = stage.child(build_stage_picture_with(s, t, Host::Single, &sh));

    // Glass media-pill chevrons beside the picture (brief 3.4), over its edges when
    // the stage is narrow, centred on the picture itself. Disabled at the ends.
    // Enabled chevrons fade out after 2 s without pointer movement over the
    // stage and return on movement or keyboard focus; reduced motion hides
    // and shows them at once. A disabled chevron stays gone (end of history).
    let chev_opacity = if s.chevrons_visible() { 1.0 } else { 0.0 };
    let chev_motion: rune::Anim = if s.reduced_motion.get() {
        rune::Anim::INSTANT
    } else {
        rune::Curve::tween(0.3, rune::Easing::EASE_OUT).into()
    };
    let chevron = |glyph: &'static Icon, tip: &'static str, disabled: bool, delta: isize| {
        let base = el()
            .key(if delta < 0 {
                "single-prev-button"
            } else {
                "single-next-button"
            })
            .role("button")
            .label(tip)
            .size(40.0, 40.0)
            .radius(20.0)
            .fill(t.p.glass)
            .center()
            .child(icon(glyph, 18.0).color(t.p.glass_ink));
        if disabled {
            base.opacity(0.0).disabled(true).a11y_hidden()
        } else {
            base.help(tip.to_string())
                .focusable(true)
                .opacity(chev_opacity)
                .opacity_motion(chev_motion)
                .cursor(rune::Cursor::Pointer)
                .hover(t.p.glass_hover)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_focus_change(move |s: &mut StudioApp, focused, _| {
                    if delta < 0 {
                        s.chev_prev_focused = focused;
                    } else {
                        s.chev_next_focused = focused;
                    }
                })
                .on_press(move |s: &mut StudioApp| step_fullscreen_result(s, delta))
        }
    };
    let prev_disabled = sh.selected_idx.is_none_or(|i| i == 0);
    let next_disabled = sh.selected_idx.is_none_or(|i| i + 1 >= total);
    if total > 1 && !s.inspect {
        stage = stage
            .child(
                el().pin(Some(chev_pin), Some(pad_top), None, Some(pad_bottom))
                    .center_y()
                    .key("single-prev")
                    .child(chevron(&icons::CHEVRON_LEFT, "Newer picture", prev_disabled, -1)),
            )
            .child(
                el().pin(None, Some(pad_top), Some(chev_pin), Some(pad_bottom))
                    .center_y()
                    .key("single-next")
                    .child(chevron(&icons::CHEVRON_RIGHT, "Older picture", next_disabled, 1)),
            );
    }

    // A quiet capsule over the top: where you are, a way back to the newest picture, the
    // run's progress and step previews.
    let mut capsule = row()
        .key("single-controls")
        .h(32.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(StudioTheme::R_LG)
        .fill(t.p.raised.alpha(0.72))
        .child(
            text(match sh.idx.or(sh.selected_idx) {
                Some(i) if total > 0 => format!("{} / {}", i + 1, total),
                _ => "0 / 0".to_string(),
            })
            .key("single-position")
            .font(Type::NUM)
            .color(t.p.muted),
        );
    if let ActiveRunPhase::Running { step, max_steps, .. } = &s.run_phase {
        let frac = if *max_steps > 0 { (*step as f32 / *max_steps as f32).clamp(0.0, 1.0) } else { 0.0 };
        capsule = capsule.child(
            row()
                .key("single-progress")
                .gap(6.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text))
                .child(ui::progress(frac, 72.0, t)),
        );
    }
    if !s.follow_latest && total > 0 {
        let newer = sh.selected_idx.unwrap_or(0);
        let latest_label = if newer > 0 {
            format!("Latest · {newer} new")
        } else {
            "Latest".to_string()
        };
        capsule = capsule.child(
            ui::button(
                &latest_label,
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                jump_to_latest,
            )
            .key("single-latest"),
        );
    }
    capsule = capsule.child(
        ui::icon_button(
            &icons::SIDEBAR,
            &format!(
                "Show or hide the panel ({})",
                crate::shortcuts::format_chord("mod+.")
            ),
            panel_docked,
            false,
            t,
            |s: &mut StudioApp| crate::panel::toggle_panel(s, Host::Single),
        )
        .key("panel-toggle"),
    );
    // The eye leaves the capsule (brief 3.4): step previews are a labelled switch in
    // the panel run row, and P still toggles them. The viewer opens whenever there
    // is a take or a run, even while the shown picture is still loading (brief 7).
    let can_open_viewer =
        total > 0 || matches!(s.run_phase, ActiveRunPhase::Running { .. });
    capsule = capsule.child(
        ui::icon_button(
            &icons::EXPAND,
            "Open viewer (F)",
            false,
            !can_open_viewer,
            t,
            open_fullscreen_viewer,
        )
        .key("single-fullscreen"),
    );
    if s.inspect {
        // Inspection: the capsule goes too; the run shows only as the picture's own
        // live line in the Viewer, and not at all here (brief 3.5).
        stage
    } else {
        stage.child(
            el().pin(Some(0.0), Some(14.0), Some(0.0), None)
                .w_full()
                .center()
                .child(capsule),
        )
    }
}

/// The in-window detail view: a column with the top bar, the artwork between its chevrons,
/// the clip transport and the composer, beside an optional fixed-width info panel.
pub fn mount_fullscreen_viewer(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    chrome: rune::ChromeInsets,
    is_full_screen: bool,
    layer: &mut Vec<El>,
) {
    if !s.viewer_fullscreen {
        return;
    }

    let k = &t.kit;
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            prompt_id,
            step,
            max_steps,
            started_at,
            ..
        } => Some((prompt_id.clone(), *step, *max_steps, *started_at)),
        _ => None,
    };
    let sh = shown(s);
    let aspect = shown_aspect(&sh);
    let Shown {
        visible,
        selected_idx,
        res: shown_res,
        idx: shown_idx,
        img: active_img,
        live: showing_preview,
        ..
    } = sh;
    let total = visible.len();
    let pos_label = if let Some(idx) = shown_idx.or(selected_idx) {
        format!("{} / {}", idx + 1, total)
    } else {
        "0 / 0".to_string()
    };
    let prev_disabled = selected_idx.is_none_or(|i| i == 0);
    let next_disabled = selected_idx.is_none_or(|i| i + 1 >= total);

    let window_width =
        memo::window_layout_with("fullscreen-viewer", |[_, _, w, _]| w).unwrap_or(1440.0);
    // During a followed live run the panel shows the live card even before previews arrive.
    // Generate forever is the exception once it has a finished picture up: the panel shows
    // that picture's details, so they change with it.
    let forever_picture = s.auto_queue && !showing_preview && shown_res.is_some();
    let following_live_run = live_run.is_some() && s.follow_latest && !forever_picture;

    let mut position = row()
        .key("fullscreen-controls")
        .h(36.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(18.0)
        .fill(t.p.glass)
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::NUM)
                .color(t.p.glass_ink),
        );
    if !s.follow_latest && total > 0 {
        // Brief 7: stepping back never moves your selection when new takes land;
        // the pill counts them instead of following.
        let newer = shown_idx.unwrap_or(0);
        let latest_label = if newer > 0 {
            format!("Latest · {newer} new")
        } else {
            "Latest".to_string()
        };
        position = position.child(
            row()
                .key("fullscreen-new-image")
                .role("button")
                .label(latest_label.clone())
                .help("Show the newest take")
                .cursor(rune::Cursor::Pointer)
                .h(26.0)
                .px(10.0)
                .center()
                .radius(13.0)
                .hover_group()
                .hover(t.p.glass_hover)
                .focus_ring(2.0, 2.0, t.p.glass_ink)
                .child(
                    text(latest_label)
                        .font(Type::LABEL)
                        .color(t.p.glass_ink)
                        .group_color(t.p.glass_hover_ink),
                )
                .on_press(jump_to_latest),
        );
    }

    let compact_toolbar = window_width < 1100.0;
    let track_width = if compact_toolbar { 48.0 } else { 100.0 };
    let mut center = row().grow(1.0).min_w(0.0).center();
    if let Some((prompt_id, step, max_steps, _)) = &live_run {
        let frac = if *max_steps > 0 {
            (*step as f32 / *max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut label = if *max_steps > 0 {
            format!("{step} / {max_steps}")
        } else {
            "Developing".to_string()
        };
        if !compact_toolbar && s.queue.len() > 1 {
            label.push_str(&format!(" · {} queued", s.queue.len() - 1));
        }
        let stop_id = prompt_id.clone();
        center = center.child(
            row()
                .key("fullscreen-live-step")
                .role("button")
                .label("Show the live run")
                .cursor(rune::Cursor::Pointer)
                .h(36.0)
                .pl(12.0)
                .pr(4.0)
                .gap(8.0)
                .center_y()
                .radius(18.0)
                .fill(t.p.glass)
                .on_press(jump_to_latest)
                .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.live))
                .child(row().key("fullscreen-progress-track").child(ui::progress(
                    frac,
                    track_width,
                    t,
                )))
                .child(text(label).font(Type::NUM).color(t.p.glass_ink))
                .child(
                    ui::media_pill(
                        &icons::STOP,
                        "Stop this run",
                        compact_toolbar,
                        false,
                        t,
                        move |s: &mut StudioApp| s.cancel_queue_job(&stop_id),
                    )
                    .key("fullscreen-stop"),
                ),
        );
    }

    let panel_v = crate::panel::panel_open(s, Host::Viewer);
    let info_toggle = ui::icon_button(
        &icons::INFO,
        if panel_v {
            if s.panel_details {
                "Panel on Make (I)"
            } else {
                "Panel on Details (I)"
            }
        } else if s.viewer_info_open {
            "Hide details (I)"
        } else {
            "Show details (I)"
        },
        if panel_v { s.panel_details } else { s.viewer_info_open },
        false,
        t,
        |s: &mut StudioApp| {
            if crate::panel::panel_open(s, Host::Viewer) {
                s.panel_details = !s.panel_details;
            } else {
                s.viewer_info_open = !s.viewer_info_open;
            }
            s.save_settings();
        },
    )
    .key("fullscreen-info-toggle");
    let close_btn = ui::icon_button(
        &icons::CLOSE,
        "Close (Esc)",
        false,
        false,
        t,
        |s: &mut StudioApp, tx: &mut Tx| {
            s.close_viewer();
            tx.animated();
        },
    )
    .key("fullscreen-close");

    // The docked panel is the only prompt home in the viewer (brief 3.3); the
    // old drawer and info column stay only for the panel-closed and Gallery cases.
    let prompt_open = panel_v;
    let tune_open = s.tune_drawer_open && !panel_v;
    let mut tools = row().gap(4.0).center_y();
    if !panel_v {
        tools = tools.child(
            ui::icon_button(
                &icons::EYE,
                if s.live_preview {
                    "Hide step previews (P)"
                } else {
                    "Show step previews (P)"
                },
                s.live_preview,
                false,
                t,
                |s: &mut StudioApp| s.live_preview = !s.live_preview,
            )
            .key("fullscreen-preview-toggle"),
        );
    }
    if s.can_open_tune_drawer() {
        tools = tools.child(
            ui::icon_button(
                &icons::COMPOSE,
                "Write a prompt (/)",
                prompt_open && !s.panel_details,
                false,
                t,
                show_prompt_panel,
            )
            .key("fullscreen-prompt-toggle"),
        );
    }
    // Window full screen (brief 7): a different thing from this viewer, with its own
    // button and keys. Esc never leaves it; this button or its key toggles it.
    let window_fs = ui::icon_button(
        if is_full_screen {
            &icons::MINIMIZE
        } else {
            &icons::EXPAND
        },
        if is_full_screen {
            "Exit full screen"
        } else if cfg!(target_os = "macos") {
            "Enter full screen (⌃⌘F)"
        } else {
            "Full screen (F11)"
        },
        is_full_screen,
        false,
        t,
        rune::TxHandler::any(|tx| tx.toggle_full_screen()),
    )
    .key("viewer-window-full-screen");
    tools = tools.child(window_fs);
    let top_bar = row()
        .key("fullscreen-topbar")
        .w_full()
        .h(36.0)
        .pl(chrome.leading)
        .pr(if panel_v || s.viewer_info_open || tune_open {
            0.0
        } else {
            chrome.trailing
        })
        .gap(8.0)
        .center_y()
        .child(position)
        .child(center)
        .child(tools.child(info_toggle).child(close_btn));

    let artwork = build_viewer_artwork(s, t, shown_res, active_img, showing_preview, aspect);

    let chevron = |glyph: &'static Icon,
                   tip: &'static str,
                   key: &'static str,
                   disabled: bool,
                   delta: isize| {
        let base = el()
            .key(key)
            .role("button")
            .label(tip)
            .size(40.0, 40.0)
            .radius(20.0)
            .fill(t.p.glass)
            .center()
            .child(icon(glyph, 18.0).color(t.p.glass_ink));
        if disabled {
            base.opacity(0.0).disabled(true).a11y_hidden()
        } else {
            base.help(tip.to_string())
                .cursor(rune::Cursor::Pointer)
                .hover(t.p.glass_hover)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_press(move |s: &mut StudioApp| step_fullscreen_result(s, delta))
        }
    };

    let artwork_row = row()
        .key("fullscreen-artwork-row")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .center_y()
        .child(chevron(
            &icons::CHEVRON_LEFT,
            "Previous image",
            "fullscreen-prev",
            prev_disabled,
            -1,
        ))
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .center()
                .child(artwork),
        )
        .child(chevron(
            &icons::CHEVRON_RIGHT,
            "Next image",
            "fullscreen-next",
            next_disabled,
            1,
        ));

    // The stage is what the modal focuses when it opens or loses its focused control, so
    // focus never falls into the prompt field and single-letter shortcuts keep working.
    // Inspection (brief 3.5) drops the top bar and chevrons: picture only, with a run
    // showing as a 2 px line along the bottom edge.
    let mut stage = if s.inspect {
        let mut st = col()
            .key("fullscreen-stage")
            .focusable(true)
            .autofocus()
            .no_focus_ring()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .padding(16.0)
            .child(
                el().grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .center()
                    .child(build_stage_picture(s, t, Host::Viewer)),
            );
        if let Some((_, step, max_steps, _)) = &live_run {
            let frac = if *max_steps > 0 {
                (*step as f32 / *max_steps as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            st = st.child(
                row()
                    .key("inspect-live-line")
                    .w_full()
                    .h(2.0)
                    .mt(8.0)
                    .fill(t.p.shadow.alpha(0.4))
                    .child(el().grow(frac.max(0.001)).h_full().fill(t.p.live))
                    .child(spacer().grow((1.0 - frac).max(0.001))),
            );
        }
        st
    } else {
        col()
            .key("fullscreen-stage")
            .focusable(true)
            .autofocus()
            .no_focus_ring()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .px(20.0)
            .pt(14.0)
            .pb(20.0)
            .gap(14.0)
            .child(top_bar)
            .child(artwork_row)
    };

    if !s.inspect
        && let Some(r) = shown_res.filter(|r| r.animated && !showing_preview)
    {
        stage = stage.child(
            row()
                .key("fullscreen-transport")
                .w_full()
                .center()
                .gap(10.0)
                .child(s.transport(vec![r.id.clone()], t)),
        );
    }

    // No floating prompt pill in the viewer: the docked panel is the only
    // prompt home here, so `/` can never resurrect an overlapping composer.
    let mut layer_popups: Vec<El> = Vec::new();
    if panel_v
        && let Some(p) = crate::composer::build_panel_popovers(s, t)
    {
        layer_popups.push(p);
    }

    // Narrow windows keep the details in a slimmer column. While the Tune drawer is open it
    // occupies that right-hand slot so the stage and composer stay unobstructed.
    let info_width = if window_width >= 1100.0 { 360.0 } else { 300.0 };
    let info = if panel_v || s.inspect || !s.viewer_info_open || tune_open {
        None
    } else if following_live_run {
        live_run.as_ref().map(|(pid, step, max_steps, started)| {
            build_live_card(s, t, pid, *step, *max_steps, *started, info_width)
        })
    } else {
        shown_res.map(|res| build_info_column_pub(s, t, res, info_width))
    };

    let mut body = row().w_full().h_full().min_h(0.0).child(stage);
    if panel_v {
        let pw = crate::panel::panel_width(window_width);
        body = body.child(crate::panel::build_create_panel(s, t, pw, layer));
    } else if tune_open {
        body = body.pr(crate::controls::TUNE_DRAWER_WIDTH);
    } else if let Some(info) = info {
        body = body.child(info);
    }
    for popup in layer_popups {
        body = body.child(popup);
    }

    let mut viewer = el()
        .key("fullscreen-viewer")
        .role("dialog")
        .label("Image detail")
        // Modal, so presses and Tab cannot reach the feed underneath. Esc goes through the
        // app's one overlay order, so whatever sits on top closes first.
        .on_key(|s: &mut StudioApp, ev, tx| {
            if s.typing() || s.transient_open() {
                return false;
            }
            match ev.key {
                rune::Key::Left => step_fullscreen_result(s, -1),
                rune::Key::Right => step_fullscreen_result(s, 1),
                _ => return false,
            }
            tx.animated();
            true
        })
        .modal_tx(false, |s: &mut StudioApp, tx: &mut Tx| {
            if !tx.key_repeat() && s.dismiss_top_overlay() {
                tx.animated();
            }
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .backdrop_blur(36.0)
        .fill(t.p.canvas.alpha(0.82))
        .transition(Transition::opacity())
        .child(body);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    // Keep Tune and the popovers in the modal's focus scope.
    if tune_open {
        let mut drawer_popups = Vec::new();
        if let Some(drawer) = crate::controls::build_tune_drawer(s, t, &mut drawer_popups) {
            viewer = viewer.child(drawer);
        }
        viewer = viewer.children(drawer_popups);
    }
    layer.push(viewer);
}

fn build_viewer_artwork(
    s: &StudioApp,
    t: &StudioTheme,
    _shown_res: Option<&GenerationResult>,
    _active_img: Option<&rune::Image>,
    _showing_preview: bool,
    _aspect: Option<f32>,
) -> El {
    // One shared stage (brief 6): the viewer picture is the single-stage picture
    // with the viewer artwork key.
    build_stage_picture(s, t, Host::Viewer)
}

fn panel(t: &StudioTheme, width: f32) -> El {
    col()
        .key("fullscreen-info")
        .w(width)
        .h_full()
        .min_h(0.)
        .padding(20.)
        .pt(64.)
        .gap(16.)
        .fill(t.p.raised)
}

/// The elapsed label on the live card. "Starting" shows only before the first step.
pub(crate) fn live_elapsed_label(clock: f64, started_at: f64, step: u32) -> String {
    if started_at > 0.0 && clock - started_at > 0.05 {
        format!("{:.0} s", clock - started_at)
    } else if step == 0 {
        "Starting".to_string()
    } else {
        String::new()
    }
}

/// The info panel during a followed live run: what is running and how far along it is.
fn build_live_card(
    s: &StudioApp,
    t: &StudioTheme,
    prompt_id: &str,
    step: u32,
    max_steps: u32,
    started_at: f64,
    width: f32,
) -> El {
    let job = s.queue.iter().find(|j| j.prompt_id == prompt_id);
    let frac = if max_steps > 0 {
        (step as f32 / max_steps as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let elapsed = live_elapsed_label(s.clock, started_at, step);
    let mut card = col().key("fullscreen-live-card").gap(12.).child(
        row()
            .gap(8.)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.live))
            .child(
                text(job.map_or_else(|| "Running".to_string(), |j| j.workflow_name.clone()))
                    .font(Type::LABEL)
                    .color(t.p.ink)
                    .truncate()
                    .grow(1.),
            ),
    );
    if let Some(summary) = job.map(|j| j.summary.clone()).filter(|v| !v.is_empty()) {
        card = card.child(
            text(summary)
                .font(TextStyle::new(15., 400.).lh(23.))
                .color(t.p.muted)
                .wrap(),
        );
    }
    let progress_width = width - 40.;
    let stop_id = prompt_id.to_string();
    card = card
        .child(ui::progress(frac, progress_width, t))
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(
                    text(if max_steps > 0 {
                        format!("Step {step} of {max_steps}")
                    } else {
                        "Developing".to_string()
                    })
                    .font(Type::NUM)
                    .color(t.p.ink),
                )
                .child(spacer())
                .child(text(elapsed).font(Type::NUM).color(t.p.faint)),
        )
        .child(
            ui::button(
                "Stop this run",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                false,
                t,
                move |s: &mut StudioApp| s.cancel_queue_job(&stop_id),
            )
            .key("fullscreen-live-stop"),
        );
    panel(t, width).child(card)
}

pub(crate) fn build_info_column_pub(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, width: f32) -> El {
    use ui::{ButtonSize::*, ButtonVariant::*};
    let mut body = col().grow(1.).min_h(0.).gap(18.).scroll(ScrollSpec {
        stick_bottom: false,
    });
    let now = if s.demo_mode {
        1_763_201_000_000 + s.clock.max(0.) as u64 * 1000
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    };
    let minutes = now.saturating_sub(r.created) / 60000;
    let age = match minutes {
        0 => "Just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    };

    // 1. Header: what made it, when, and the two quiet take actions.
    let mut header = row().w_full().gap(8.).center_y();
    if r.action.needs_source() {
        header = header.child(ui::media_badge(
            r.action.label(),
            Some(t.tint(r.action).0),
            t,
        ))
    }
    let fav = r.id.clone();
    header = header
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(2.)
                .child(
                    text(if r.workflow.is_empty() {
                        r.title.clone()
                    } else {
                        r.workflow.clone()
                    })
                    .font(Type::LABEL)
                    .color(t.p.ink)
                    .truncate(),
                )
                .child(text(age).font(Type::SMALL).color(t.p.faint)),
        )
        .child(
            ui::icon_button(
                if s.favorites.contains(&fav) {
                    &icons::STAR
                } else {
                    &icons::STAR_OFF
                },
                "Favorite (S)",
                false,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_favorite(&fav),
            )
            .key("fullscreen-fav"),
        );
    if s.can_delete_result(r) {
        let id = r.id.clone();
        header = header.child(
            row()
                .key("fullscreen-delete")
                .role("button")
                .label("Delete")
                .help("Delete".to_string())
                .size(32., 32.)
                .center()
                .radius(8.)
                .cursor(rune::Cursor::Pointer)
                .hover_group()
                .hover(t.p.danger_bg)
                .focus_ring(2., 2., t.p.accent_text)
                .child(
                    icon(&icons::TRASH, 16.)
                        .color(t.p.muted)
                        .group_color(t.p.danger),
                )
                .on_press(move |s: &mut StudioApp| s.delete_confirm_id = Some(id.clone())),
        )
    }
    body = body.child(header);

    // Keep the full recipe and rerun actions next to Compare.
    let id = r.id.clone();
    let toggle = id.clone();
    let reuse = id.clone();
    body = body.child(
        row()
            .w_full()
            .gap(8.)
            .child(
                ui::button(
                    "Reuse",
                    Primary,
                    Md,
                    r.prompt.is_empty(),
                    t,
                    move |s: &mut StudioApp| {
                        s.reuse_result_all(&reuse);
                        s.page = crate::state::Page::Studio;
                        s.workspace_mode = crate::state::WorkspaceMode::App;
                        s.panel_viewer = true;
                        s.panel_details = false;
                        s.save_settings();
                        s.focus_composer = true;
                    },
                )
                .help("Put its prompt, model, size and settings back".to_string())
                .key("fullscreen-reuse-all")
                .grow(1.),
            )
            .child(
                ui::button(
                    "Rerun",
                    Secondary,
                    Md,
                    r.prompt.is_empty(),
                    t,
                    move |s: &mut StudioApp| s.rerun(&id),
                )
                .key("fullscreen-rerun")
                .grow(1.),
            )
            .child(
                ui::button(
                    if s.tray().contains(&toggle) {
                        "In compare"
                    } else {
                        "Compare"
                    },
                    Secondary,
                    Md,
                    false,
                    t,
                    move |s: &mut StudioApp| s.toggle_compare(&toggle),
                )
                .key("fullscreen-compare")
                .grow(1.),
            ),
    );

    if s.tray().len() >= 2 {
        body = body.child(
            ui::button(
                "Open comparison",
                Ghost,
                Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    crate::compare::open(s);
                },
            )
            .key("fullscreen-open-compare"),
        );
    }

    if !r.animated {
        let mut grid = col().w_full().gap(6.);
        for pair in [
            [ActionKind::Vary, ActionKind::Edit],
            [ActionKind::Animate, ActionKind::Upscale],
        ] {
            let mut line = row().w_full().gap(6.);
            for a in pair {
                let id = r.id.clone();
                let blocker = s.action_blocker(a, r);
                let disabled = blocker.is_some();
                let mut btn = ui::button_icon(
                    icons::action(a),
                    a.label(),
                    Secondary,
                    Md,
                    disabled,
                    t,
                    move |s: &mut StudioApp, tx: &mut Tx| {
                        s.arm_action_in_viewer(a, &id, true);
                        tx.animated();
                    },
                )
                .grow(1.)
                .key(format!("fullscreen-{}", a.label().to_lowercase()));
                if let Some(why) = blocker {
                    btn = btn.help(why);
                }
                if !disabled {
                    btn = btn.press_scale(0.97);
                }
                line = line.child(btn)
            }
            grid = grid.child(line)
        }
        body = body.child(grid);
    }

    // 3. Prompt, with Copy and Use beside its label.
    let prompt = prompt_text(&r.prompt);
    if !prompt.is_empty() {
        let id = r.id.clone();
        let copy_id = r.id.clone();
        body = body.child(
            col()
                .gap(6.)
                .child(
                    row()
                        .w_full()
                        .gap(2.)
                        .center_y()
                        .child(ui::section_label("Prompt", t))
                        .child(spacer())
                        .child(
                            ui::button(
                                "Copy", Ghost, Sm, false, t,
                                move |s: &mut StudioApp| s.copy_result_prompt(&copy_id),
                            )
                            .key("fullscreen-copy-text"),
                        )
                        .child(
                            ui::button("Use", Ghost, Sm, false, t, move |s: &mut StudioApp| {
                                s.reuse_result_prompt(&id)
                            })
                            .help("Put this prompt in the prompt bar".to_string())
                            .key("fullscreen-copy-prompt"),
                        ),
                )
                .child(
                    text(prompt)
                        .font(TextStyle::new(15., 400.).lh(23.))
                        .color(t.p.ink)
                        .wrap(),
                ),
        )
    }

    // 4. Avoid.
    if let Some((_, _, neg)) = negative_prompt_text(&r.prompt).filter(|(_, _, v)| !v.is_empty()) {
        body = body.child(
            col()
                .gap(6.)
                .child(ui::section_label("Avoid", t))
                .child(text(neg).font(Type::SMALL).color(t.p.muted).wrap()),
        )
    }

    // 5. Lineage.
    let children: Vec<_> = s.children_of(&r.id).collect();
    if r.parent.is_some() || !children.is_empty() {
        let mut family = col().key("fullscreen-lineage").gap(6.);
        if let Some(id) = &r.parent {
            family = family.child(ui::section_label("Made from", t));
            if let Some(p) = s.feed_results().find(|x| &x.id == id) {
                let id = id.clone();
                family = family.child(
                    row()
                        .gap(8.)
                        .center_y()
                        .cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| view_take(s, &id))
                        .child(
                            crate::compare::media(s, p, t, SurfaceFit::Fill)
                                .size(56., 56.)
                                .clip_rounded(8.),
                        )
                        .child(
                            text(p.title.clone())
                                .font(Type::SMALL)
                                .color(t.p.ink)
                                .truncate()
                                .grow(1.),
                        )
                        .child(icon(&icons::CHEVRON_RIGHT, 14.).color(t.p.muted)),
                )
            } else {
                family = family.child(
                    text("The source is no longer in this project")
                        .font(Type::SMALL)
                        .color(t.p.faint),
                )
            }
        }
        if !children.is_empty() {
            let mut thumbs = row().flex_wrap().gap(6.);
            for child in children {
                let id = child.id.clone();
                thumbs = thumbs.child(
                    crate::compare::media(s, child, t, SurfaceFit::Fill)
                        .size(56., 56.)
                        .clip_rounded(8.)
                        .cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut StudioApp| view_take(s, &id))
                        .child(
                            el().absolute(4., 4.)
                                .size(6., 6.)
                                .radius(3.)
                                .fill(t.tint(child.action).0),
                        ),
                )
            }
            family = family
                .child(ui::section_label("Made into", t))
                .child(thumbs)
        }
        body = body.child(family)
    }

    // 6. Parameters. Prompt and Avoid show above; the action is the badge, so its raw id
    // never shows here.
    let params = rune::memo(
        "viewer-take-params",
        (&r.id, s.takes_revision, t.dark),
        || {
            let mut params = col().gap(6.).child(ui::section_label("Settings", t));
            for (k, v) in take_params(r) {
                if matches!(k.as_str(), "Prompt" | "Avoid" | "Action" | "Workflow") {
                    continue;
                }
                let is_seed = k == "Seed";
                let mut line = row()
                    .center_y()
                    .gap(6.)
                    .min_h(24.)
                    .child(text(k).w(84.).color(t.p.faint).font(Type::SMALL))
                    .child(text(v).font(Type::NUM_LG).color(t.p.ink).grow(1.).wrap());
                if is_seed {
                    let id = r.id.clone();
                    line = line.child(
                        ui::icon_button(
                            &icons::SEED,
                            "Use this seed",
                            false,
                            false,
                            t,
                            move |s: &mut StudioApp| s.reuse_result_seed(&id),
                        )
                        .size(24., 24.)
                        .key("fullscreen-reuse-seed"),
                    )
                }
                params = params.child(line)
            }
            params
        },
    );
    body = body.child(params);

    let id = r.id.clone();
    panel(t, width).child(body).child(
        ui::button(
            "Open in graph",
            Ghost,
            Sm,
            r.prompt.is_empty(),
            t,
            move |s: &mut StudioApp| {
                s.close_viewer();
                s.open_result_in_graph(&id);
            },
        )
        .key("fullscreen-graph"),
    )
}

#[cfg(test)]
mod follow_take_tests {
    use super::*;
    use crate::state::take_seed;
    use comfy_core::types::SeedMode;
    use comfy_core::workflows::primary_prompt_target;
    use rune::{Env, Runtime};
    use std::sync::Arc;

    /// A take made with workflow `wf_id`: its own prompt text and seed, and with
    /// `model` set, a model file named after it.
    fn take_from(
        s: &StudioApp,
        wf_id: &str,
        id: &str,
        text: &str,
        model: bool,
    ) -> GenerationResult {
        let wf = s.workflows.iter().find(|w| w.id == wf_id).unwrap();
        let mut r = s
            .results
            .iter()
            .find(|r| !r.animated && !r.prompt.is_empty())
            .unwrap()
            .as_ref()
            .clone();
        r.id = id.into();
        r.prompt_id = format!("job-{id}");
        r.workflow = wf.name.clone();
        r.prompt = wf.prompt.clone();
        r.action = ActionKind::Create;
        r.parent = None;
        r.project = None;
        let (nid, key, _) = primary_prompt_target(&r.prompt).unwrap();
        r.prompt.get_mut(&nid).unwrap().inputs.insert(key, text.into());
        for n in r.prompt.values_mut() {
            for (k, v) in n.inputs.iter_mut() {
                if model && k.ends_with("_name") && v.as_str().is_some_and(|f| f.ends_with(".safetensors")) {
                    *v = format!("{id}.safetensors").into();
                }
                if k == "seed" || k == "noise_seed" {
                    *v = 4242.into();
                }
            }
        }
        r
    }

    fn model_of(p: &comfy_core::types::Prompt, id: &str) -> bool {
        let want = format!("{id}.safetensors");
        p.values()
            .any(|n| n.inputs.values().any(|v| v.as_str() == Some(want.as_str())))
    }

    /// Two workflows with a prompt field, a take from each (`a` newest) and a draft
    /// in the panel that matches neither.
    fn setup() -> (Runtime<StudioApp>, String, String) {
        setup_with(true)
    }

    fn setup_with(model: bool) -> (Runtime<StudioApp>, String, String) {
        let mut s = StudioApp::init();
        let wfs: Vec<String> = s
            .choices(ActionKind::Create, None)
            .into_iter()
            .filter(|w| primary_prompt_target(&w.prompt).is_some())
            .map(|w| w.id.clone())
            .collect();
        let (wa, wb) = (wfs[0].clone(), wfs[1].clone());
        let names = |id: &str| s.workflows.iter().find(|w| w.id == id).unwrap().name.clone();
        assert_ne!(names(&wa), names(&wb));
        let b = take_from(&s, &wb, "take-b", "a lighthouse at dusk", model);
        let a = take_from(&s, &wa, "take-a", "a red fox in snow", model);
        s.results.insert(0, Arc::new(b));
        s.results.insert(0, Arc::new(a));
        s.invalidate_takes();
        s.queue.clear();
        s.run_phase = crate::state::ActiveRunPhase::Idle;
        s.auto_queue = false;
        s.select_workflow(&wb);
        s.prompt_edit.replace_text("my unsent draft");
        s.selected_result_id = Some("take-a".into());
        s.follow_latest = false;
        let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
        rt.frame(0.);
        (rt, wa, wb)
    }

    fn open(rt: &mut Runtime<StudioApp>) {
        rt.update(|s, tx| open_fullscreen_viewer(s, tx));
        rt.frame(0.016);
    }

    #[test]
    fn opening_a_take_loads_its_prompt_workflow_and_model() {
        let (mut rt, wa, _) = setup();
        open(&mut rt);
        let s = &rt.state;
        assert_eq!(s.prompt_edit.text, "a red fox in snow");
        assert_eq!(s.active_workflow_id, wa);
        assert!(model_of(&s.active_workflow().unwrap().prompt, "take-a"));
        assert!(s.toasts.is_empty(), "the viewer loads quietly");
        assert!(s.viewer_fullscreen);
    }

    #[test]
    fn navigating_to_a_take_from_another_workflow_switches_the_panel() {
        let (mut rt, _, wb) = setup();
        open(&mut rt);
        rt.update(|s, _| step_fullscreen_result(s, 1));
        let s = &rt.state;
        assert_eq!(s.selected_result_id.as_deref(), Some("take-b"));
        assert_eq!(s.prompt_edit.text, "a lighthouse at dusk");
        assert_eq!(s.active_workflow_id, wb);
        assert!(model_of(&s.active_workflow().unwrap().prompt, "take-b"));
    }

    #[test]
    fn a_new_take_arriving_leaves_the_panel_alone() {
        let (mut rt, wa, wb) = setup();
        rt.update(|s, _| s.follow_latest = true);
        open(&mut rt);
        let fresh = take_from(&rt.state, &wb, "take-new", "a brand new take", true);
        rt.update(move |s, _| s.push_new_result(fresh));
        rt.frame(0.032);
        let s = &rt.state;
        assert_eq!(s.selected_result_id.as_deref(), Some("take-new"));
        assert_eq!(s.prompt_edit.text, "a red fox in snow");
        assert_eq!(s.active_workflow_id, wa);
    }

    #[test]
    fn a_take_without_a_prompt_leaves_the_panel_unchanged() {
        let (mut rt, _, wb) = setup();
        rt.update(|s, _| {
            let mut r = s.take("take-a").unwrap().clone();
            r.prompt.clear();
            let i = s.result_index("take-a").unwrap();
            s.results[i] = Arc::new(r);
            s.invalidate_takes();
        });
        open(&mut rt);
        assert_eq!(rt.state.prompt_edit.text, "my unsent draft");
        assert_eq!(rt.state.active_workflow_id, wb);
    }

    #[test]
    fn closing_untouched_restores_the_draft_and_an_edit_is_kept() {
        let (mut rt, _, wb) = setup();
        let draft = rt.state.active_workflow().cloned();
        open(&mut rt);
        rt.update(|s, _| step_fullscreen_result(s, 1));
        rt.update(|s, _| s.close_viewer());
        assert_eq!(rt.state.prompt_edit.text, "my unsent draft");
        assert_eq!(rt.state.active_workflow_id, wb);
        assert_eq!(rt.state.active_workflow().cloned(), draft);

        // Reopened on the take it closed on; an edit there stays after closing.
        open(&mut rt);
        assert_eq!(rt.state.prompt_edit.text, "a lighthouse at dusk");
        rt.update(|s, _| s.prompt_edit.replace_text("a lighthouse at dawn"));
        rt.update(|s, _| s.close_viewer());
        assert_eq!(rt.state.prompt_edit.text, "a lighthouse at dawn");
    }

    #[test]
    fn generating_from_the_viewer_keeps_the_loaded_settings() {
        // Models the server has, so the run is allowed.
        let (mut rt, wa, _) = setup_with(false);
        open(&mut rt);
        let queued = rt.state.queue.len();
        rt.update(|s, _| s.generate(s.clock));
        assert!(rt.state.queue.len() > queued, "the run was submitted");
        rt.update(|s, _| s.close_viewer());
        assert_eq!(rt.state.prompt_edit.text, "a red fox in snow");
        assert_eq!(rt.state.active_workflow_id, wa);
    }

    #[test]
    fn random_seed_mode_survives_and_fixed_shows_the_takes_seed() {
        let (mut rt, _, _) = setup();
        rt.update(|s, _| s.seed_mode = SeedMode::Random);
        open(&mut rt);
        assert_eq!(rt.state.seed_mode, SeedMode::Random);
        rt.update(|s, _| s.close_viewer());

        rt.update(|s, _| s.seed_mode = SeedMode::Fixed);
        open(&mut rt);
        assert_eq!(rt.state.seed_mode, SeedMode::Fixed);
        let seed = take_seed(&rt.state.active_workflow().unwrap().prompt);
        assert_eq!(seed, take_seed(&rt.state.take("take-a").unwrap().prompt));
        assert!(seed.is_some());
    }
}
