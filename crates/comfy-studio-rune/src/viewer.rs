use crate::pixel_icons;
use crate::scenes;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use rune::{Cursor, El, Icon, SurfaceFit, Tx, col, el, icon, row, scene_clock, spacer, text};
use std::sync::atomic::{AtomicBool, Ordering};

#[allow(dead_code)]
pub static EXPAND: Icon = Icon {
    name: pixel_icons::EXPAND.name,
    view: pixel_icons::EXPAND.view,
    body: pixel_icons::EXPAND.body,
};

static VIEWER_ENTERED_NATIVE_FS: AtomicBool = AtomicBool::new(false);

pub fn open_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if !s.viewer_fullscreen {
        s.viewer_fullscreen = true;
        // Drop focus from the prompt field so Esc and the arrow keys reach the viewer.
        tx.blur();
        if !VIEWER_ENTERED_NATIVE_FS.swap(true, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

pub fn close_fullscreen_viewer(s: &mut StudioApp, tx: &mut Tx) {
    if s.viewer_fullscreen {
        s.viewer_fullscreen = false;
        if VIEWER_ENTERED_NATIVE_FS.swap(false, Ordering::Relaxed) {
            tx.toggle_full_screen();
        }
    }
}

pub fn step_fullscreen_result(s: &mut StudioApp, delta: isize) {
    if s.results.is_empty() {
        return;
    }
    let current_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().position(|r| &r.id == rid))
        .unwrap_or(0);
    let next_idx = (current_idx as isize + delta).clamp(0, s.results.len() as isize - 1) as usize;
    if let Some(res) = s.results.get(next_idx) {
        let id = res.id.clone();
        s.select_result(&id);
    }
}

fn pixel_icon_btn(
    t: &StudioTheme,
    glyph: &'static Icon,
    label: &str,
    disabled: bool,
) -> El {
    let fg = if disabled { t.p.faint } else { t.p.ink };
    let mut btn = el()
        .role("button")
        .label(label)
        .size(28.0, 28.0)
        .radius(4.0)
        .center()
        .fill(t.p.panel)
        .border(1.0, if disabled { t.p.line } else { t.p.frame })
        .child(icon(glyph, 14.0).color(fg));
    if !disabled {
        btn = btn.cursor(Cursor::Pointer);
    }
    btn
}

fn pixel_switch(t: &StudioTheme, on: bool, label: &str) -> El {
    let track_fill = if on { t.p.coral } else { t.p.panel };
    let thumb_fill = if on { t.p.on_coral } else { t.p.ink };
    let track = row()
        .w(28.0)
        .h(16.0)
        .padding(2.0)
        .radius(4.0)
        .fill(track_fill)
        .border(1.0, t.p.frame)
        .center_y()
        .child(if on { spacer() } else { el() })
        .child(el().size(10.0, 10.0).radius(2.0).fill(thumb_fill))
        .child(if on { el() } else { spacer() });

    row()
        .role("switch")
        .label(label)
        .center_y()
        .gap(6.0)
        .cursor(Cursor::Pointer)
        .child(track)
        .child(
            text("FOLLOW")
                .font(Type::PX_LABEL)
                .color(if on { t.p.ink } else { t.p.muted }),
        )
}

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
    let is_running = live_run.is_some();

    let total = s.results.len();
    let selected_idx = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().position(|r| &r.id == rid))
        .or_else(|| (!s.results.is_empty()).then_some(0));
    let selected_res = selected_idx.and_then(|i| s.results.get(i));

    let active_img = if is_running && s.follow_latest {
        s.live_preview_image
            .as_ref()
            .or_else(|| selected_res.and_then(|r| s.result_images.get(&r.id)))
    } else {
        selected_res.and_then(|r| s.result_images.get(&r.id))
    };

    let stage = if let Some(img) = active_img {
        col()
            .w_full()
            .h_full()
            .center()
            .px(32.0)
            .pt(48.0)
            .pb(84.0)
            .child(
                el().key("fullscreen-artwork")
                    .w_full()
                    .h_full()
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            )
    } else if let Some(res) = selected_res {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(8.0)
            .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.faint))
            .child(
                text(res.title.clone())
                    .font(Type::BODY)
                    .color(t.p.muted),
            )
    } else {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(8.0)
            .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.faint))
            .child(
                text("No image selected")
                    .font(Type::BODY)
                    .color(t.p.muted),
            )
    };

    let pos_label = if let Some(idx) = selected_idx {
        format!("{} / {}", idx + 1, total)
    } else {
        "0 / 0".to_string()
    };

    let prev_disabled = selected_idx.is_none_or(|i| i == 0);
    let next_disabled = selected_idx.is_none_or(|i| i + 1 >= total);

    let mut prev_btn = pixel_icon_btn(t, &pixel_icons::CHEVRON_LEFT, "Previous image", prev_disabled)
        .key("fullscreen-prev");
    if !prev_disabled {
        prev_btn = prev_btn.on_press(|s: &mut StudioApp| step_fullscreen_result(s, -1));
    }

    let mut next_btn = pixel_icon_btn(t, &pixel_icons::CHEVRON_RIGHT, "Next image", next_disabled)
        .key("fullscreen-next");
    if !next_disabled {
        next_btn = next_btn.on_press(|s: &mut StudioApp| step_fullscreen_result(s, 1));
    }

    let mut bottom_capsule = row()
        .key("fullscreen-controls")
        .center_y()
        .gap(10.0)
        .px(12.0)
        .py(8.0)
        .radius(6.0)
        .fill(t.p.card);
    bottom_capsule = t
        .framed(bottom_capsule)
        .child(prev_btn)
        .child(
            text(pos_label)
                .key("fullscreen-position")
                .font(Type::PX)
                .color(t.p.ink),
        )
        .child(next_btn)
        .child(el().w(1.0).h(16.0).fill(t.p.line));

    if !s.follow_latest && !s.results.is_empty() {
        let new_pill = row()
            .key("fullscreen-new-image")
            .role("button")
            .label("New image")
            .cursor(Cursor::Pointer)
            .h(28.0)
            .px(10.0)
            .radius(4.0)
            .center_y()
            .fill(t.p.brass)
            .on_press(|s: &mut StudioApp| {
                if let Some(first) = s.results.first() {
                    let id = first.id.clone();
                    s.select_result(&id);
                }
            })
            .child(
                text("NEW IMAGE")
                    .font(Type::PX_LABEL)
                    .color(t.p.on_brass),
            );
        bottom_capsule = bottom_capsule.child(t.framed(new_pill));
    }

    bottom_capsule = bottom_capsule
        .child(
            pixel_switch(t, s.follow_latest, "Follow latest")
                .key("fullscreen-follow-latest")
                .on_press(|s: &mut StudioApp| {
                    s.follow_latest = !s.follow_latest;
                    if s.follow_latest
                        && let Some(first) = s.results.first()
                    {
                        let id = first.id.clone();
                        s.select_result(&id);
                    }
                }),
        )
        .child(el().w(1.0).h(16.0).fill(t.p.line))
        .child(
            pixel_icon_btn(t, &pixel_icons::CLOSE, "Close full screen", false)
                .key("fullscreen-close")
                .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| close_fullscreen_viewer(s, tx)),
        );

    let mut overlay = col().absolute(0.0, 0.0).w_full().h_full();

    if let Some((step, max_steps)) = live_run {
        let frac = if max_steps > 0 {
            (step as f32 / max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let step_text = if max_steps > 0 {
            format!("STEP {step} / {max_steps}")
        } else {
            "DEVELOPING".to_string()
        };
        let bar_pill = row()
            .key("fullscreen-live-step")
            .px(12.0)
            .py(6.0)
            .gap(10.0)
            .center_y()
            .radius(6.0)
            .fill(t.p.card)
            .child(el().size(6.0, 6.0).radius(1.0).fill(t.p.coral))
            .child(
                row()
                    .key("fullscreen-progress-track")
                    .child(scenes::pixel_progress_bar(
                        24,
                        frac,
                        8.0,
                        8.0,
                        2.0,
                        t.p.coral,
                        t.p.line,
                    )),
            )
            .child(text(step_text).font(Type::PX).color(t.p.ink));

        overlay = overlay.child(
            row()
                .w_full()
                .pt(16.0)
                .center()
                .child(t.framed(bar_pill)),
        );
    }

    overlay = overlay
        .child(spacer())
        .child(row().w_full().pb(20.0).center().child(bottom_capsule));

    let stars = scenes::starfield(t, reduced_motion, scene_clock().now);

    let mut viewer = el()
        .key("fullscreen-viewer")
        .role("dialog")
        .label("Full screen image viewer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.p.deep)
        .child(stars)
        .child(stage)
        .child(overlay);

    if !reduced_motion {
        viewer = viewer.token_motion(k.motion.overlay);
    }

    layer.push(viewer);
}
