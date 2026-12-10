//! Shared desktop controls. Builders accept plain data and callbacks.

use crate::icons;
use crate::shortcuts::format_chord;
use crate::theme::{StudioTheme, Type};
use rune::{Color, Cursor, El, Icon, ScrollSpec, col, el, icon, row, spacer, text};

// Toasts --------------------------------------------------------------------

/// How serious a toast is. Sets the accent bar colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Success,
    Error,
}

/// The follow-up a toast can offer. Interpreted by the caller, so `ui.rs` stays free of
/// app state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    OpenWorkflows,
    RetryConnect,
    OpenServer,
    ViewLogs,
    OpenGallery,
    UndoSize,
    UseWorkflowPrompt,
}

/// One floating message in the stack.
#[derive(Clone, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub tone: ToastTone,
    pub message: String,
    /// Optional (button label, action) pair.
    pub action: Option<(String, ToastAction)>,
}

// Scrolling ------------------------------------------------------------------

/// The one vertical scroll viewport for pages and sheets: a column that takes
/// the height its parent leaves, with `min_h(0.0)` so it can shrink below its
/// content, over one full width child. The viewport must be a column, not a
/// plain box: a row stretches its column child to the viewport height, so the
/// runtime measures no overflow and the wheel moves nothing.
pub fn scroll_viewport(key: &str, child: El) -> El {
    col().key(key.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(child)
}

// Buttons -------------------------------------------------------------------

/// Visual weight of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    #[allow(dead_code)]
    Ghost,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    /// 28 px tall.
    Sm,
    /// 32 px tall.
    Md,
}

pub fn button<S: 'static>(
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    button_tx(label, variant, size, disabled, t, move |s, _| on_press(s))
}

pub fn button_tx<S: 'static>(
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    button_content(None, label, variant, size, disabled, t, on_press)
}
pub fn button_icon<S: 'static>(
    glyph: &'static Icon,
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    button_content(Some(glyph), label, variant, size, disabled, t, move |s, _| {
        on_press(s)
    })
}
fn button_content<S: 'static>(
    glyph: Option<&'static Icon>,
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    let p = &t.p;
    let (h, px) = match size {
        ButtonSize::Sm => (28.0_f32, 10.0_f32),
        ButtonSize::Md => (32.0, 12.0),
    };
    let (fill, border_w, border_c, fg, hover) = match variant {
        ButtonVariant::Primary => (
            p.accent,
            0.0,
            Color::TRANSPARENT,
            p.on_accent,
            p.accent_hover,
        ),
        ButtonVariant::Secondary => (p.raised, 1.0, p.line_strong, p.ink, p.hover),
        ButtonVariant::Ghost => (
            Color::TRANSPARENT,
            0.0,
            Color::TRANSPARENT,
            p.muted,
            p.hover,
        ),
        ButtonVariant::Danger => (
            p.danger_bg,
            0.0,
            p.danger,
            p.danger,
            p.danger_bg.mix(p.danger, 0.12),
        ),
    };

    let mut el = row()
        .role("button")
        .label(label)
        .h(h)
        .px(px)
        .center()
        .radius(8.0)
        .press(if variant == ButtonVariant::Primary {
            p.accent_press
        } else {
            p.press
        })
        .fill(fill)
        .hover(if disabled { fill } else { hover })
        .focus_ring(2.0, 2.0, p.accent_text);
    if let Some(g) = glyph {
        el = el.gap(6.).child(icon(g, 16.).color(fg))
    }
    el = el.child(text(label).font(Type::LABEL).color(fg));

    if border_w > 0.0 {
        el = el.border(border_w, border_c);
    }

    if disabled {
        el.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        el.cursor(Cursor::Pointer).on_press_tx(on_press)
    }
}

/// A round-cornered ghost icon button with a 32x32 hit area, a hover fill, a tooltip and an
/// accessibility label. `active` gives it a `card` pill and an ink icon.
pub fn icon_button<S: 'static>(
    glyph: &'static Icon,
    tip: &str,
    active: bool,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let fg = if std::ptr::eq(glyph, &crate::icons::STAR) {
        p.favorite
    } else if active {
        p.ink
    } else if disabled {
        p.faint
    } else {
        p.muted
    };
    let bg = if active { p.press } else { Color::TRANSPARENT };

    let el = row()
        .role("button")
        .label(tip)
        .help(tip.to_string())
        .size(32.0, 32.0)
        .center()
        .radius(8.0)
        .fill(bg)
        .hover(if disabled { bg } else { p.hover })
        .focus_ring(2.0, 2.0, p.accent_text)
        .child(icon(glyph, 16.0).color(fg));

    if disabled {
        el.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        el.cursor(Cursor::Pointer).on_press(on_press)
    }
}

/// Composer chip with an optional value.
pub fn chip<S: 'static>(
    label: &str,
    value: &str,
    active: bool,
    open: bool,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let lit = active || open;
    let fg = if lit { p.accent_text } else { p.muted };
    let fill = if lit { p.accent_bg } else { Color::TRANSPARENT };

    let text_content = if value.is_empty() {
        label.to_string()
    } else {
        format!("{label} {value}")
    };

    let el = row()
        .role("button")
        .label(text_content.clone())
        .h(30.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(if disabled { fill } else { p.hover })
        .focus_ring(2.0, 2.0, p.accent_text)
        .child(text(text_content).font(Type::SMALL).color(fg));

    if disabled {
        el.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        el.cursor(Cursor::Pointer).on_press(on_press)
    }
}

// Badges --------------------------------------------------------------------

/// Tone of a small status badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    /// Live work in progress (coral).
    #[allow(dead_code)]
    Live,
    Ok,
    Warn,
    Danger,
}

/// A small soft status pill.
pub fn badge(label: &str, tone: BadgeTone, t: &StudioTheme) -> El {
    let p = &t.p;
    let alpha = if t.dark { 0.16 } else { 0.10 };
    let (fg, bg) = match tone {
        BadgeTone::Neutral => (p.muted, p.hover),
        BadgeTone::Live => (p.live, p.accent_bg),
        BadgeTone::Ok => (p.ok, p.ok.alpha(alpha)),
        BadgeTone::Warn => (p.warn, p.warn.alpha(alpha)),
        BadgeTone::Danger => (p.danger, p.danger.alpha(alpha)),
    };
    row()
        .h(20.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(bg)
        .child(text(label).font(Type::SMALL).color(fg))
}

// Switch --------------------------------------------------------------------

/// The one canonical switch: a rounded track with a sliding thumb. Coral track when on;
/// `disabled` dims and drops the handler.
pub fn switch<S: 'static>(
    on: bool,
    disabled: bool,
    t: &StudioTheme,
    on_toggle: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let track_fill = if on { p.accent } else { p.line_strong };
    let thumb_fill = p.on_accent;

    let track = row()
        .w(32.0)
        .h(18.0)
        .padding(2.0)
        .radius(9.0)
        .fill(track_fill)
        .center_y()
        .child(if on { spacer() } else { el() })
        .child(el().size(14.0, 14.0).radius(7.0).fill(thumb_fill))
        .child(if on { el() } else { spacer() });

    let sw = row()
        .role("switch")
        .checked(on)
        .min_h(20.0)
        .center_y()
        .focus_ring(2.0, 2.0, p.accent_text)
        .child(track);

    if disabled {
        sw.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        sw.cursor(Cursor::Pointer).on_press(on_toggle)
    }
}

// Labels, keycaps, cards ----------------------------------------------------

/// A quiet section heading in `faint`, sentence case Inter.
pub fn section_label(label: &str, t: &StudioTheme) -> El {
    text(label.to_string()).font(Type::SECTION).color(t.p.faint)
}

pub fn media_pill<S: 'static>(
    g: &'static Icon,
    label: &str,
    icon_only: bool,
    disabled: bool,
    t: &StudioTheme,
    press: impl Fn(&mut S) + 'static,
) -> El {
    let hover_fg = t.p.glass_hover_ink;
    let mut e = row()
        .h(28.)
        .radius(14.)
        .gap(5.)
        .center()
        .role("button")
        .label(label)
        .help(label.to_owned())
        .fill(t.p.glass)
        .backdrop_blur(12.)
        .hover_group()
        .hover(t.p.glass_hover)
        .focus_ring(2., 2., t.p.glass_ink)
        .child(icon(g, 14.).color(t.p.glass_ink).group_color(hover_fg));
    if icon_only {
        e = e.w(28.)
    } else {
        e = e.px(10.).child(
            text(label.to_string())
                .font(Type::LABEL)
                .color(t.p.glass_ink)
                .group_color(hover_fg),
        )
    }
    if disabled {
        e.disabled(true).opacity(0.45).cursor(Cursor::NotAllowed)
    } else {
        e.cursor(Cursor::Pointer).press_scale(0.92).on_press(press)
    }
}
pub fn media_badge(label: &str, dot: Option<Color>, t: &StudioTheme) -> El {
    let mut e = row()
        .h(20.)
        .px(7.)
        .gap(4.)
        .center_y()
        .radius(6.)
        .fill(t.p.glass);
    if let Some(c) = dot {
        e = e.child(el().size(6., 6.).radius(3.).fill(c))
    }
    e.child(
        text(label.to_string())
            .font(Type::NUM_SM)
            .color(t.p.glass_ink),
    )
}
pub fn menu_row<S: 'static>(
    label: &str,
    detail: &str,
    selected: bool,
    t: &StudioTheme,
    pick: impl Fn(&mut S) + 'static,
) -> El {
    let mut r = row()
        .role("menuitemradio")
        .label(label)
        .checked(selected)
        .focus_selected(selected)
        .w_full()
        .h(32.)
        .px(8.)
        .radius(6.)
        .center_y()
        .gap(6.)
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., t.p.accent_text)
        .hover(t.p.hover)
        .on_press(pick)
        .child(text(label).font(Type::LABEL).color(t.p.ink).truncate())
        .child(spacer())
        .child(text(detail).font(Type::SMALL).color(t.p.muted));
    if selected {
        r = r.child(icon(&icons::CHECK, 14.).color(t.p.ink))
    }
    r
}

pub fn progress(frac: f32, width: f32, t: &StudioTheme) -> El {
    el().size(width, 3.)
        .radius(1.5)
        .fill(t.p.line_strong)
        .child(
            el().size(width * frac.clamp(0., 1.), 3.)
                .radius(1.5)
                .fill(t.p.live),
        )
}
pub fn slider<S: 'static>(
    label: &str,
    value: f64,
    lo: f64,
    hi: f64,
    step: f64,
    t: &StudioTheme,
    change: impl Fn(&mut S, f64) + Clone + 'static,
) -> El {
    let hi = hi.max(lo + step.max(f64::EPSILON));
    let step = step.max(f64::EPSILON);
    let f = ((value - lo) / (hi - lo)).clamp(0., 1.) as f32;
    let drag = change.clone();
    let snap = move |v: f64| (lo + ((v - lo) / step).round() * step).clamp(lo, hi);
    row()
        .role("slider")
        .label(label)
        .focusable(true)
        .focus_ring(2., 2., t.p.accent_text)
        .cursor(Cursor::Pointer)
        .h(20.)
        .w_full()
        .center_y()
        .on_drag(move |s: &mut S, d, _| {
            if !d.cancelled() {
                drag(
                    s,
                    snap(lo + f64::from((d.x / d.w.max(1.)).clamp(0., 1.)) * (hi - lo)),
                )
            }
        })
        .on_step(move |s: &mut S, delta, _| change(s, snap(value + delta as f64 * step)))
        .child(el().h(4.).grow(f).radius(2.).fill(t.p.ink))
        .child(
            el().size(14., 14.)
                .radius(7.)
                .fill(t.p.on_accent)
                .border(1., t.p.line_strong),
        )
        .child(el().h(4.).grow(1. - f).radius(2.).fill(t.p.line_strong))
}
pub fn segmented<S: 'static>(
    labels: &[&str],
    selected: usize,
    t: &StudioTheme,
    pick: impl Fn(&mut S, usize) + Clone + 'static,
) -> El {
    segmented_options(labels, &[], None, selected, t, pick)
}
pub fn segmented_options<S: 'static>(
    labels: &[&str],
    glyphs: &[&'static Icon],
    disabled: Option<(usize, &str)>,
    selected: usize,
    t: &StudioTheme,
    pick: impl Fn(&mut S, usize) + Clone + 'static,
) -> El {
    let mut r = row()
        .role("segmented")
        .w_full()
        .h(28.)
        .padding(2.)
        .radius(8.)
        .fill(if t.dark { t.p.well } else { t.p.press });
    for (i, label) in labels.iter().enumerate() {
        let cb = pick.clone();
        let active = i == selected;
        let fg = if active { t.p.ink } else { t.p.muted };
        let mut seg = row()
            .key(format!("segment-{label}"))
            .role("segment")
            .label(*label)
            .checked(active)
            .focus_selected(active)
            .h(24.)
            .grow(1.)
            .radius(6.)
            .center()
            .gap(4.)
            .focus_ring(2., 2., t.p.accent_text);
        if let Some(g) = glyphs.get(i) {
            seg = seg.child(icon(g, 14.).color(fg))
        }
        seg = seg.child(text(label.to_string()).font(Type::LABEL).color(fg));
        seg = if let Some((_, reason)) = disabled.filter(|(index, _)| *index == i) {
            seg.disabled(true)
                .opacity(0.45)
                .help(reason.to_owned())
                .cursor(Cursor::NotAllowed)
        } else {
            seg.cursor(Cursor::Pointer)
                .on_press(move |s: &mut S| cb(s, i))
        };
        if active {
            seg = seg
                .fill(t.p.floating)
                .border(1., t.p.line)
                .box_shadow(t.small_shadow())
        }
        r = r.child(seg)
    }
    r
}

/// A keycap showing a chord in the platform's own glyphs.
pub fn keycap(chord: &str, t: &StudioTheme) -> El {
    row()
        .px(6.0)
        .h(20.0)
        .center()
        .radius(5.0)
        .fill(t.p.hover)
        .child(
            text(format_chord(chord))
                .font(Type::NUM_SM)
                .color(t.p.muted),
        )
}

pub fn stepper<S: 'static>(
    value: El,
    t: &StudioTheme,
    decrement: impl Fn(&mut S) + 'static,
    increment: impl Fn(&mut S) + 'static,
) -> El {
    row()
        .center_y()
        .gap(4.)
        .child(icon_button(&icons::MINUS, "Decrease", false, false, t, decrement).size(28., 28.))
        .child(value.min_w(44.))
        .child(icon_button(&icons::PLUS, "Increase", false, false, t, increment).size(28., 28.))
}

/// A plain card: `card` fill, a 1 px hairline and `R_MD` corners, no shadow. Float it with `t.floating` when it
/// should lift.
pub fn card_surface(t: &StudioTheme, child: El) -> El {
    col()
        .radius(StudioTheme::R_MD)
        .fill(t.p.raised)
        .border(1.0, t.p.line)
        .child(child)
}

// Toast stack ----------------------------------------------------------------

/// Floating toasts, bottom-right. The caller pins the returned column to the corner of the
/// window. Each toast is a card with a tone accent bar on its leading edge, an optional
/// action button, and a `x` close button.
pub fn toast_stack<S: 'static>(
    toasts: &[ToastItem],
    t: &StudioTheme,
    on_dismiss: impl Fn(&mut S, u64) + Clone + 'static,
    on_action: impl Fn(&mut S, ToastAction) + Clone + 'static,
) -> El {
    let p = &t.p;
    let mut stack = col().gap(8.0).items_end().w(360.0);

    for toast in toasts {
        let accent = match toast.tone {
            ToastTone::Info => p.accent_text,
            ToastTone::Success => p.ok,
            ToastTone::Error => p.danger,
        };
        let id = toast.id;
        let dismiss = on_dismiss.clone();

        let mut card = row()
            .key(format!("toast-{id}"))
            .w_full()
            .items_start()
            .fill(p.floating)
            .border(1.0, p.line)
            .box_shadow(t.soft_shadow())
            .radius(StudioTheme::R_MD)
            .clip_rounded(StudioTheme::R_MD)
            .pl(12.)
            .child(
                row().pt(10.0).child(
                    icon(
                        match toast.tone {
                            ToastTone::Info => &icons::INFO,
                            ToastTone::Success => &icons::CHECK,
                            ToastTone::Error => &icons::ALERT,
                        },
                        16.,
                    )
                    .color(accent),
                ),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .py(9.0)
                    .pl(10.0)
                    .pr(6.0)
                    .gap(6.0)
                    .child(
                        text(toast.message.clone())
                            .font(Type::SMALL)
                            .color(p.ink)
                            .wrap(),
                    ),
            );

        let mut trailing = col().center().py(7.0).pr(10.0).gap(6.0);
        if let Some((label, action)) = &toast.action {
            let act = action.clone();
            let on_action = on_action.clone();
            trailing = trailing.child(
                row()
                    .role("button")
                    .label(label.clone())
                    .cursor(Cursor::Pointer)
                    .px(9.0)
                    .h(22.0)
                    .center()
                    .radius(11.0)
                    .fill(p.accent_bg)
                    .focus_ring(2.0, 2.0, p.accent_text)
                    .on_press(move |s: &mut S| on_action(s, act.clone()))
                    .child(text(label.clone()).font(Type::SMALL).color(p.accent_text)),
            );
        }
        trailing = trailing.child(
            row()
                .role("button")
                .label("Dismiss")
                .cursor(Cursor::Pointer)
                .size(20.0, 20.0)
                .center()
                .radius(10.0)
                .hover(p.ink.alpha(0.08))
                .focus_ring(2.0, 2.0, p.accent_text)
                .on_press(move |s: &mut S| dismiss(s, id))
                .child(icon(&icons::CLOSE, 11.0).color(p.muted)),
        );

        card = card.child(trailing);
        stack = stack.child(card);
    }

    stack
}
