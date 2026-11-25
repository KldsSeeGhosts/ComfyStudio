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
use std::sync::atomic::{AtomicBool, Ordering};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: icons::EXPAND.name,
    view: icons::EXPAND.view,
    body: icons::EXPAND.body,
};

static VIEWER_ENTERED_NATIVE_FS: AtomicBool = AtomicBool::new(false);

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if !s.viewer_fullscreen {
        s.viewer_fullscreen = true;
        if let Some(id) = s.selected_result_id.clone().filter(|id| {
            s.results
                .iter()
                .any(|r| &r.id == id && r.media == comfy_core::types::MediaKind::Video)
        }) {
            s.clip_hover(&id, true, s.reduced_motion.get())
        }
        // Drop focus from the prompt field so Esc and the arrow keys reach the viewer.
        // The viewer opens over the window as it is: no native full screen, which on a Mac
        // is a slow switch to another space for what should be one tap.
        tx.blur();
        tx.animated();
    }
}

pub fn close_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if s.viewer_fullscreen {
        s.viewer_fullscreen = false;
        s.stop_playback();
        if VIEWER_ENTERED_NATIVE_FS.swap(false, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

/// Shows or hides the prompt bar over the full screen viewer. Opening it puts the
/// caret in the prompt; closing it hands the keys back to the viewer.
pub fn toggle_viewer_prompt(s: &mut StudioApp, tx: &mut Tx) {
    s.viewer_prompt_open = !s.viewer_prompt_open;
    if s.viewer_prompt_open {
        s.focus_composer = true;
    } else {
        tx.blur();
    }
    tx.animated();
}

/// Whether the prompt bar is showing inside the full screen viewer rather than on the page.
pub fn prompt_in_viewer(s: &StudioApp) -> bool {
    s.viewer_fullscreen && s.viewer_prompt_open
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
        s.select_result(&id);
    }
}
fn visible_results(s: &StudioApp) -> Vec<&GenerationResult> {
    if s.page == crate::state::Page::Gallery {
        crate::library_views::gallery_results(s)
    } else {
        s.feed_results()
            .filter(|r| !s.feed_favorites || s.favorites.contains(&r.id))
            .collect()
    }
}

/// What the viewer shows: the selected picture, or while following, the newest one that
/// has loaded (the last stays up until the next is ready), or the run's step preview.
pub struct Shown<'a> {
    pub visible: Vec<&'a GenerationResult>,
    pub selected_idx: Option<usize>,
    pub selected_res: Option<&'a GenerationResult>,
    pub res: Option<&'a GenerationResult>,
    pub idx: Option<usize>,
    pub img: Option<&'a rune::Image>,
    /// The picture is the running job's step preview.
    pub live: bool,
}

pub fn shown(s: &StudioApp) -> Shown<'_> {
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let visible = visible_results(s);
    let selected_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| visible.iter().position(|r| &r.id == rid))
        .or_else(|| (!visible.is_empty()).then_some(0));
    let selected_res = selected_idx.and_then(|i| visible.get(i).copied());
    // With preview on, a followed run shows its step frames. With it off, or until the
    // first frame lands, the last finished picture stays up until the next one has loaded.
    let live = (is_running && s.follow_latest && s.live_preview)
        .then_some(s.live_preview_image.as_ref())
        .flatten();
    let loaded = |r: &GenerationResult| r.animated || s.result_images.get(&r.id).is_some();
    let res = selected_res
        .filter(|r| !s.follow_latest || loaded(r))
        .or_else(|| {
            s.follow_latest
                .then(|| visible.iter().copied().find(|r| loaded(r)))
                .flatten()
        })
        .or(selected_res);
    let idx = res.and_then(|r| visible.iter().position(|v| v.id == r.id));
    let img = live.or_else(|| res.and_then(|r| s.result_images.get(&r.id)));
    Shown { selected_idx, selected_res, res, idx, img, live: live.is_some(), visible }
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

/// Create's single view: one picture fills the page above the prompt bar and follows each
/// new one, as the full screen viewer does. The last picture stays up until the next has
/// loaded; with step previews on, a running picture develops in place.
pub fn build_single_stage(s: &StudioApp, t: &StudioTheme) -> El {
    let sh = shown(s);
    let aspect = shown_aspect(&sh).unwrap_or(1.0);
    let total = sh.visible.len();
    let mut stage = col()
        .key("single-stage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .center()
        .px(72.0)
        .pt(64.0)
        // The prompt bar floats over the bottom of the page.
        .pb(196.0);

    if let Some(r) = sh.res.filter(|r| r.animated && !sh.live) {
        stage = stage.child(
            crate::compare::media(s, r, t, SurfaceFit::Fit)
                .matched(format!("art-{}", r.id))
                .key("single-artwork")
                .aspect_fit(aspect)
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD),
        );
    } else if let Some(img) = sh.img {
        let mut frame = el();
        if let Some(r) = sh.res.filter(|_| !sh.live) {
            frame = frame.matched(format!("art-{}", r.id));
        }
        let pic = if sh.live {
            "single-pic-live".to_string()
        } else {
            format!("single-pic-{}", sh.res.map_or("none", |r| r.id.as_str()))
        };
        let fade = rune::SpringPair::new(rune::tok::motion::DRIFT, rune::tok::motion::DRIFT);
        stage = stage.child(
            frame
                .key("single-artwork")
                .aspect_fit(aspect)
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.well)
                .box_shadow(t.large_shadow())
                .child(
                    el().key(pic)
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .pixels_fit(img.pixels(), SurfaceFit::Fit)
                        .transition(Transition::opacity().springs(fade)),
                ),
        );
    } else {
        let note = if total == 0 { "Your next picture shows here" } else { "Loading the picture" };
        stage = stage.child(
            col()
                .key("single-artwork")
                .center()
                .gap(8.0)
                .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
                .child(text(note).font(Type::BODY).color(t.p.muted)),
        );
    }

    let chevron = |glyph: &'static Icon, tip: &'static str, disabled: bool, delta: isize| {
        el().size(40.0, 40.0)
            .radius(20.0)
            .fill(t.p.raised.alpha(0.55))
            .center()
            .child(
                ui::icon_button(glyph, tip, false, disabled, t, move |s: &mut StudioApp| {
                    step_fullscreen_result(s, delta)
                })
                .hover(t.p.ink.alpha(0.08)),
            )
    };
    let prev_disabled = sh.selected_idx.is_none_or(|i| i == 0);
    let next_disabled = sh.selected_idx.is_none_or(|i| i + 1 >= total);
    if total > 1 {
        stage = stage
            .child(
                el().pin(Some(16.0), Some(0.0), None, Some(140.0))
                    .center_y()
                    .key("single-prev")
                    .child(chevron(&icons::CHEVRON_LEFT, "Newer picture", prev_disabled, -1)),
            )
            .child(
                el().pin(None, Some(0.0), Some(16.0), Some(140.0))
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
        capsule = capsule.child(
            ui::button("Latest", ui::ButtonVariant::Ghost, ui::ButtonSize::Sm, false, t, |s: &mut StudioApp| {
                if let Some(first) = visible_results(s).first() {
                    let id = first.id.clone();
                    s.select_result(&id);
                }
            })
            .key("single-latest"),
        );
    }
    capsule = capsule.child(
        ui::icon_button(
            &icons::EYE,
            if s.live_preview { "Hide step previews (P)" } else { "Show step previews (P)" },
            s.live_preview,
            false,
            t,
            |s: &mut StudioApp| s.live_preview = !s.live_preview,
        )
        .key("single-preview-toggle"),
    );
    capsule = capsule.child(
        ui::icon_button(&icons::EXPAND, "Full screen", false, sh.res.is_none(), t, |_: &mut StudioApp| {})
            .key("single-fullscreen")
            .on_press_tx(open_fullscreen_viewer),
    );
    stage.child(
        el().pin(Some(0.0), Some(14.0), Some(0.0), None)
            .w_full()
            .center()
            .child(capsule),
    )
}

/// The full screen detail view: the image on the left with edge chevrons, and a quiet
/// 340 px info column on the right with the prompt, parameters and actions.
pub fn mount_fullscreen_viewer(
    s: &StudioApp,
    t: &StudioTheme,
    reduced_motion: bool,
    layer: &mut Vec<El>,
) {
    if !s.viewer_fullscreen {
        return;
    }

    let k = &t.kit;
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            step, max_steps, ..
        } => Some((*step, *max_steps)),
        _ => None,
    };

    let sh = shown(s);
    let aspect = shown_aspect(&sh);
    let Shown {
        visible,
        selected_idx,
        selected_res,
        res: shown_res,
        idx: shown_idx,
        img: active_img,
        live: showing_preview,
    } = sh;
    let total = visible.len();

    let pos_label = if let Some(idx) = shown_idx.or(selected_idx) {
        format!("{} / {}", idx + 1, total)
    } else {
        "0 / 0".to_string()
    };
    let prev_disabled = selected_idx.is_none_or(|i| i == 0);
    let next_disabled = selected_idx.is_none_or(|i| i + 1 >= total);

    let mut composer_popups = None;
    let mut image_col = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .center()
        .padding(64.0)
        .pt(64.0)
        .pb(72.0);

    if let Some(r) = shown_res.filter(|r| r.animated && !showing_preview) {
        image_col = image_col.child(
            crate::compare::media(s, r, t, SurfaceFit::Fit)
                .matched(format!("art-{}", r.id))
                .key("fullscreen-artwork")
                .aspect_fit(aspect.unwrap_or(1.))
                .radius(16.)
                .clip_rounded(16.),
        );
    } else if let Some(img) = active_img {
        // The picture flies out of its tile into the viewer, and back on close.
        let hero = (!showing_preview)
            .then(|| shown_res.map(|r| format!("art-{}", r.id)))
            .flatten();
        let mut artwork = el();
        if let Some(id) = hero {
            artwork = artwork.matched(id);
        }
        // The frame stays put while the picture inside it changes: each new picture
        // fades in over the last, so following a run never flashes to empty.
        let pic = if showing_preview {
            "viewer-pic-live".to_string()
        } else {
            format!("viewer-pic-{}", shown_res.map_or("none", |r| r.id.as_str()))
        };
        let fade = rune::SpringPair::new(rune::tok::motion::DRIFT, rune::tok::motion::DRIFT);
        image_col = image_col.child(
            artwork
                .key("fullscreen-artwork")
                .aspect_fit(aspect.unwrap_or(1.0))
                .radius(StudioTheme::R_MD)
                .clip_rounded(StudioTheme::R_MD)
                .fill(t.p.well)
                .box_shadow(t.large_shadow())
                .transition(Transition::scale(0.94).combined(Transition::opacity()))
                .child(
                    el().key(pic)
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .pixels_fit(img.pixels(), SurfaceFit::Fit)
                        .transition(Transition::opacity().springs(fade)),
                ),
        );
    } else if let Some(res) = shown_res {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
                .child(text(res.title.clone()).font(Type::BODY).color(t.p.muted)),
        );
    } else {
        image_col = image_col.child(
            col()
                .center()
                .gap(8.0)
                .child(icon(&icons::IMAGE, 24.0).color(t.p.faint))
                .child(text("No image selected").font(Type::BODY).color(t.p.muted)),
        );
    }

    let chevron = |glyph: &'static Icon, tip: &'static str, disabled: bool, delta: isize| {
        el().size(42.0, 42.0)
            .radius(21.0)
            .fill(t.p.raised.alpha(0.55))
            .center()
            .child(
                ui::icon_button(glyph, tip, false, disabled, t, move |s: &mut StudioApp| {
                    step_fullscreen_result(s, delta)
                })
                .hover(t.p.ink.alpha(0.08)),
            )
    };

    image_col = image_col
        .child(
            el().pin(Some(8.0), Some(0.0), None, Some(0.0))
                .center_y()
                .child(chevron(
                    &icons::CHEVRON_LEFT,
                    "Previous image",
                    prev_disabled,
                    -1,
                ))
                .key("fullscreen-prev"),
        )
        .child(
            el().pin(None, Some(0.0), Some(8.0), Some(0.0))
                .center_y()
                .child(chevron(
                    &icons::CHEVRON_RIGHT,
                    "Next image",
                    next_disabled,
                    1,
                ))
                .key("fullscreen-next"),
        );

    let mut bottom_capsule = row()
        .key("fullscreen-controls")
        .h(36.0)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .radius(StudioTheme::R_LG)
        .fill(t.p.glass)
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::NUM)
                .color(t.p.glass_ink),
        );

    if !s.follow_latest && !s.results.is_empty() {
        bottom_capsule = bottom_capsule.child(
            ui::button(
                "Latest",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    if let Some(first) = visible_results(s).first() {
                        let id = first.id.clone();
                        s.select_result(&id);
                    }
                },
            )
            .key("fullscreen-new-image"),
        );
    }
    if let Some(r) = selected_res.filter(|r| r.animated) {
        bottom_capsule = bottom_capsule.child(s.transport(vec![r.id.clone()], t))
    }

    let preview_tip = if s.live_preview {
        "Hide step previews (P)"
    } else {
        "Show step previews (P)"
    };
    bottom_capsule = bottom_capsule.child(
        ui::icon_button(&icons::EYE, preview_tip, s.live_preview, false, t, |s: &mut StudioApp| {
            s.live_preview = !s.live_preview;
        })
        .key("fullscreen-preview-toggle"),
    );
    let prompt_open = s.viewer_prompt_open;
    bottom_capsule = bottom_capsule.child(
        ui::icon_button(
            &icons::COMPOSE,
            if prompt_open {
                "Hide the prompt (/)"
            } else {
                "Write a prompt (/)"
            },
            prompt_open,
            false,
            t,
            |_: &mut StudioApp| {},
        )
        .key("fullscreen-prompt-toggle")
        .on_press_tx(toggle_viewer_prompt),
    );

    let mut bottom = col()
        .pin(Some(0.0), None, Some(0.0), Some(18.0))
        .w_full()
        .px(24.0)
        .gap(12.0)
        .center()
        .child(bottom_capsule);
    if prompt_open {
        let (card, popups) = crate::composer::build_composer(s, t);
        composer_popups = popups;
        bottom = bottom.child(
            el().w_full()
                .max_w(760.0)
                // Presses on the bar's padding stay off the picture behind it.
                .on_press(|_: &mut StudioApp| {})
                .child(card.matched("prompt-bar")),
        );
        image_col = image_col.pb(228.0);
    }
    image_col = image_col.child(bottom);

    let window_width =
        memo::window_layout_with("fullscreen-viewer", |[_, _, w, _]| w).unwrap_or(1440.0);
    // Narrow windows keep the prompt, parameters and actions in a slimmer column.
    let info_width = if window_width >= 1100.0 { 360.0 } else { 300.0 };
    // During a followed live run the image is the preview, so no result's details or
    // Delete are shown beside it.
    let info = shown_res
        .filter(|_| !showing_preview)
        .map(|res| build_info_column(s, t, res, info_width));

    let close_btn = ui::icon_button(
        &icons::CLOSE,
        "Close detail view",
        false,
        false,
        t,
        |_: &mut StudioApp| {},
    )
    .key("fullscreen-close")
    .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| close_fullscreen_viewer(s, tx));

    let mut overlay = col().absolute(0.0, 0.0).w_full().h_full();

    if let Some((step, max_steps)) = live_run {
        let frac = if max_steps > 0 {
            (step as f32 / max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let step_label = if max_steps > 0 {
            format!("{step} / {max_steps}")
        } else {
            "Developing".to_string()
        };
        let bar_pill = row()
            .key("fullscreen-live-step")
            .h(32.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .radius(StudioTheme::R_LG)
            .fill(t.p.raised.alpha(0.72))
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.p.accent_text))
            .child(
                row()
                    .key("fullscreen-progress-track")
                    .child(ui::progress(frac, 120.0, t)),
            )
            .child(text(step_label).font(Type::SMALL).color(t.p.ink));

        overlay = overlay.child(
            el().pin(Some(0.0), Some(14.0), Some(0.0), None)
                .w_full()
                .center()
                .child(bar_pill),
        );
    }

    overlay = overlay.child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(image_col)
            .child(info.unwrap_or_else(|| el().size(0.0, 0.0))),
    );
    overlay = overlay.child(
        el().pin(None, Some(58.0), Some(18.0), None)
            .size(38.0, 38.0)
            .radius(19.0)
            .fill(t.p.raised.alpha(0.78))
            .center()
            .child(close_btn),
    );

    let mut viewer = el()
        .key("fullscreen-viewer")
        .role("dialog")
        .label("Image detail")
        // Modal, so presses and Tab cannot reach the composer and feed underneath.
        // Esc goes through the app's overlay order first, so a confirmation opened from
        // here closes before the viewer does.
        .on_key(|s: &mut StudioApp, ev, _| match ev.key {
            _ if s.prompt_edit.focused || s.negative_edit.focused => false,
            rune::Key::Left => {
                step_fullscreen_result(s, -1);
                true
            }
            rune::Key::Right => {
                step_fullscreen_result(s, 1);
                true
            }
            _ => false,
        })
        .modal_tx(false, |s: &mut StudioApp, tx: &mut Tx| {
            s.dismiss_top_overlay();
            if !s.viewer_fullscreen {
                s.viewer_fullscreen = true;
                close_fullscreen_viewer(s, tx);
            }
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        // The feed stays there, blurred to colour, so the picture opens over where it was.
        .backdrop_blur(36.0)
        .fill(t.p.canvas.alpha(0.82))
        .transition(Transition::opacity())
        .child(overlay);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    layer.push(viewer);
    layer.extend(composer_popups);
    if prompt_open {
        let mut drawer_popups = Vec::new();
        if let Some(drawer) = crate::controls::build_tune_drawer(s, t, &mut drawer_popups) {
            layer.push(drawer);
        }
        layer.extend(drawer_popups);
    }
}

fn build_info_column(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, width: f32) -> El {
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

    // The prompt leads; one quiet line says what made it and when.
    let prompt = prompt_text(&r.prompt);
    let mut meta = vec![];
    if r.action.needs_source() {
        meta.push(r.action.lineage_label().to_string());
    }
    meta.push(r.workflow.clone());
    meta.push(age);
    body = body.child(
        col()
            .gap(6.)
            // Clear of the close button pinned in the panel's corner.
            .pr(28.)
            .child(
                text(if prompt.is_empty() {
                    r.title.clone()
                } else {
                    prompt.clone()
                })
                .font(TextStyle::new(15., 450.).lh(23.))
                .color(t.p.ink)
                .wrap(),
            )
            .child(
                text(meta.join("  ·  "))
                    .font(Type::SMALL)
                    .color(t.p.faint)
                    .wrap(),
            ),
    );

    // The two things people do most get real buttons: put this take's settings back
    // in the prompt bar, or make it again. Both close the viewer so you see it happen.
    let id = r.id.clone();
    let reuse = id.clone();
    let rerun = id.clone();
    let toggle = id.clone();
    let fav = id.clone();
    let graph = id.clone();
    let no_recipe = r.prompt.is_empty();
    let back_to_prompt = |s: &mut StudioApp| {
        s.viewer_fullscreen = false;
        s.stop_playback();
        s.focus_composer = true;
    };
    body = body.child(
        row()
            .w_full()
            .gap(6.)
            .child(
                ui::button_icon(
                    &icons::SLIDERS,
                    "Reuse",
                    Primary,
                    Md,
                    no_recipe,
                    t,
                    move |s: &mut StudioApp| {
                        s.reuse_result_all(&reuse);
                        back_to_prompt(s)
                    },
                )
                .help("Put its prompt, model, size and settings back".to_string())
                .press_scale(0.96)
                .grow(1.)
                .key("fullscreen-reuse-all"),
            )
            .child(
                ui::button_icon(
                    &icons::RERUN,
                    "Rerun",
                    Secondary,
                    Md,
                    no_recipe,
                    t,
                    move |s: &mut StudioApp| {
                        s.rerun(&rerun);
                        back_to_prompt(s)
                    },
                )
                .help("Make it again with a new seed".to_string())
                .press_scale(0.96)
                .grow(1.)
                .key("fullscreen-rerun"),
            ),
    );
    let mut tools = row()
        .gap(2.)
        .center_y()
        .child(
            ui::icon_button(
                &icons::COPY,
                "Copy prompt",
                false,
                no_recipe,
                t,
                move |s: &mut StudioApp| s.copy_result_prompt(&id),
            )
            .key("fullscreen-copy-prompt"),
        )
        .child(
            ui::icon_button(
                &icons::COMPARE,
                "Compare",
                s.tray().contains(&toggle),
                false,
                t,
                move |s: &mut StudioApp| s.toggle_compare(&toggle),
            )
            .key("fullscreen-compare"),
        )
        .child(
            ui::icon_button(
                if s.favorites.contains(&fav) {
                    &icons::STAR
                } else {
                    &icons::STAR_OFF
                },
                "Favorite",
                false,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_favorite(&fav),
            )
            .key("fullscreen-fav"),
        )
        .child(
            ui::icon_button(
                &icons::GRAPH,
                "Open in graph",
                false,
                no_recipe,
                t,
                |_: &mut StudioApp| {},
            )
            .key("fullscreen-graph")
            .on_press_tx(move |s: &mut StudioApp, tx| {
                close_fullscreen_viewer(s, tx);
                s.open_result_in_graph(&graph)
            }),
        )
        .child(spacer());
    if s.can_delete_result(r) {
        let id = r.id.clone();
        tools = tools.child(
            row()
                .key("fullscreen-delete")
                .role("button")
                .label("Delete")
                .help("Delete".to_string())
                .size(32., 32.)
                .center()
                .radius(8.)
                .cursor(rune::Cursor::Pointer)
                .hover(t.p.danger.alpha(0.12))
                .press_scale(0.94)
                .on_press(move |s: &mut StudioApp| s.delete_confirm_id = Some(id.clone()))
                .child(icon(&icons::TRASH, 16.).color(t.p.danger)),
        )
    }
    body = body.child(tools);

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
                    |_: &mut StudioApp| {},
                )
                .grow(1.)
                .key(format!("fullscreen-{}", a.label().to_lowercase()));
                if let Some(why) = blocker {
                    btn = btn.help(why);
                }
                if !disabled {
                    btn = btn
                        .press_scale(0.97)
                        .on_press_tx(move |s: &mut StudioApp, tx| {
                            close_fullscreen_viewer(s, tx);
                            s.arm_action(a, &id, true)
                        })
                }
                line = line.child(btn)
            }
            grid = grid.child(line)
        }
        body = body.child(grid);
    }

    if let Some((_, _, neg)) = negative_prompt_text(&r.prompt).filter(|(_, _, v)| !v.is_empty()) {
        body = body.child(
            col()
                .gap(4.)
                .child(ui::section_label("Avoid", t))
                .child(text(neg).font(Type::SMALL).color(t.p.muted).wrap()),
        )
    }
    let children: Vec<_> = s.children_of(&r.id).collect();
    let parent = r
        .parent
        .as_ref()
        .and_then(|id| s.feed_results().find(|x| &x.id == id));
    if parent.is_some() || !children.is_empty() {
        let mut thumbs = row().key("fullscreen-lineage").flex_wrap().gap(6.);
        for (take, from) in parent
            .into_iter()
            .map(|p| (p, true))
            .chain(children.into_iter().map(|c| (c, false)))
        {
            let id = take.id.clone();
            let mut thumb = crate::compare::media(s, take, t, SurfaceFit::Fill)
                .role("button")
                .label(if from { "Made from" } else { "Made into" })
                .help(if from {
                    "Made from".to_string()
                } else {
                    take.action.lineage_label().to_string()
                })
                .size(52., 52.)
                .radius(8.)
                .clip_rounded(8.)
                .cursor(rune::Cursor::Pointer)
                .press_scale(0.95)
                .on_press(move |s: &mut StudioApp| s.select_result(&id));
            if from {
                thumb = thumb.outline(1.5, 1.5, t.p.line_strong);
            }
            thumbs = thumbs.child(thumb);
        }
        body = body.child(
            col()
                .gap(6.)
                .child(ui::section_label("Family", t))
                .child(thumbs),
        )
    }
    let params = rune::memo(
        "viewer-take-params",
        (&r.id, s.takes_revision, t.dark),
        || {
            let mut params = col().gap(6.);
            for (k, v) in take_params(r) {
                if matches!(k.as_str(), "Prompt" | "Avoid" | "Action" | "Workflow") {
                    continue;
                }
                let is_seed = k == "Seed";
                let mut line = row()
                    .center_y()
                    .gap(6.)
                    .child(text(k).w(76.).color(t.p.faint).font(Type::SMALL))
                    .child(text(v).font(Type::NUM).color(t.p.ink).grow(1.).truncate());
                if is_seed {
                    let id = r.id.clone();
                    line = line.child(
                        ui::icon_button(
                            &icons::SEED,
                            "Lock this seed",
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
    body = body.child(
        col()
            .gap(8.)
            .child(ui::section_label("Settings", t))
            .child(params),
    );
    col()
        .key("fullscreen-info")
        .w(width)
        .h_full()
        .min_h(0.)
        .padding(20.)
        .pt(68.)
        .gap(16.)
        .fill(t.p.raised.alpha(0.55))
        .border_sides([1., 0., 0., 0.], t.p.line)
        .child(body)
}
