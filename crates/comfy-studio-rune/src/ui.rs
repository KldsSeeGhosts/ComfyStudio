//! The Pixel Voyage component kit: the one place shared chrome (buttons, chips, badges,
//! switches, keycaps, cards, toasts) is drawn, so every page looks and behaves the same.
//!
//! Builders are generic over the app state `S` and take plain data, so this module never
//! imports `crate::state`. Colours come from `StudioTheme`; coral stays reserved for act,
//! live, selection and focus.

use crate::pixel_icons;
use crate::shortcuts::format_chord;
use crate::theme::{StudioTheme, Type};
use rune::{col, el, icon, row, spacer, text, Color, Cursor, El, Icon};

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
    RetryConnect,
    OpenServer,
    ViewLogs,
    OpenGallery,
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

// Buttons -------------------------------------------------------------------

/// Visual weight of a button. Only `Primary` gets the 2 px coral frame.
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
    /// 26 px tall.
    Sm,
    /// 32 px tall.
    Md,
}

/// A pressable labelled button with hover, press feedback, a disabled state and a focus
/// ring. `Primary` fills coral and carries the pixel frame; `Danger` uses `p.danger`.
pub fn button<S: 'static>(
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let (h, px) = match size {
        ButtonSize::Sm => (26.0_f32, 10.0_f32),
        ButtonSize::Md => (32.0, 14.0),
    };
    let (fill, border_w, border_c, fg, hover) = match variant {
        ButtonVariant::Primary => (p.coral, 2.0, p.frame, p.on_coral, p.coral.mix(p.ink, 0.12)),
        ButtonVariant::Secondary => (p.card, 1.0, p.frame, p.ink, p.card.mix(p.ink, 0.06)),
        ButtonVariant::Ghost => (
            Color::TRANSPARENT,
            0.0,
            Color::TRANSPARENT,
            p.muted,
            p.ink.alpha(0.06),
        ),
        ButtonVariant::Danger => (
            p.danger_bg,
            1.0,
            p.danger,
            p.danger,
            p.danger_bg.mix(p.danger, 0.15),
        ),
    };

    let mut el = row()
        .role("button")
        .label(label)
        .h(h)
        .px(px)
        .center()
        .radius(4.0)
        .fill(fill)
        .hover(if disabled { fill } else { hover })
        .focus_ring(2.0, 1.0, p.coral)
        .child(text(label.to_string()).font(Type::LABEL).color(fg));

    if border_w > 0.0 {
        el = el.border(border_w, border_c);
    }
    if variant == ButtonVariant::Primary {
        el = el.box_shadow(t.hard_shadow());
    }

    if disabled {
        el.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        el.cursor(Cursor::Pointer).on_press(on_press)
    }
}

/// A square pixel icon button with at least a 28x28 hit area, a hover fill, a tooltip and an
/// accessibility label. `active` tints the icon coral.
pub fn icon_button<S: 'static>(
    glyph: &'static Icon,
    tip: &str,
    active: bool,
    disabled: bool,
    t: &StudioTheme,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let fg = if active {
        p.coral
    } else if disabled {
        p.faint
    } else {
        p.muted
    };
    let bg = if active { p.coral_bg } else { Color::TRANSPARENT };

    let el = row()
        .role("button")
        .label(tip)
        .help(tip.to_string())
        .size(28.0, 28.0)
        .center()
        .radius(4.0)
        .fill(bg)
        .hover(if disabled { bg } else { p.ink.alpha(0.08) })
        .focus_ring(2.0, 1.0, p.coral)
        .child(icon(glyph, 15.0).color(fg));

    if disabled {
        el.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        el.cursor(Cursor::Pointer).on_press(on_press)
    }
}

/// A 28 px composer chip: label (or pixel glyph) plus a value. `open` and `active` both get
/// the coral border and tint.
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
    let fg = if lit { p.coral } else { p.ink };
    let border = if lit { p.coral } else { p.line };
    let fill = if lit { p.coral_bg } else { p.panel };

    let text_content = if value.is_empty() {
        label.to_string()
    } else {
        format!("{label} {value}")
    };

    let el = row()
        .role("button")
        .label(text_content.clone())
        .h(28.0)
        .px(9.0)
        .gap(5.0)
        .center_y()
        .radius(4.0)
        .fill(fill)
        .border(1.0, border)
        .hover(if disabled { fill } else { fill.mix(p.ink, 0.05) })
        .focus_ring(2.0, 1.0, p.coral)
        .child(text(text_content).font(Type::PX).color(fg));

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

/// A small outlined status word in pixel type.
pub fn badge(label: &str, tone: BadgeTone, t: &StudioTheme) -> El {
    let p = &t.p;
    let (fg, bg, border) = match tone {
        BadgeTone::Neutral => (p.muted, p.panel, p.line),
        BadgeTone::Live => (p.coral, p.coral_bg, p.coral),
        BadgeTone::Ok => (p.ok, p.sea_bg, p.ok),
        BadgeTone::Warn => (p.warn, p.warn.alpha(0.15), p.warn),
        BadgeTone::Danger => (p.danger, p.danger_bg, p.danger),
    };
    row()
        .h(20.0)
        .px(7.0)
        .center_y()
        .radius(3.0)
        .fill(bg)
        .border(1.0, border)
        .child(text(label.to_uppercase()).font(Type::PX_LABEL).color(fg))
}

// Switch --------------------------------------------------------------------

/// The one canonical switch: a square pixel track with a sliding thumb. Coral track when
/// on; `disabled` dims and drops the handler.
pub fn pixel_switch<S: 'static>(
    on: bool,
    disabled: bool,
    t: &StudioTheme,
    on_toggle: impl Fn(&mut S) + 'static,
) -> El {
    let p = &t.p;
    let track_fill = if on { p.coral } else { p.panel };
    let thumb_fill = if on { p.on_coral } else { p.muted };
    let border = if on { p.frame } else { p.line };

    let track = row()
        .w(30.0)
        .h(16.0)
        .padding(2.0)
        .radius(4.0)
        .fill(track_fill)
        .border(1.0, border)
        .center_y()
        .child(if on { spacer() } else { el() })
        .child(el().size(10.0, 10.0).radius(2.0).fill(thumb_fill))
        .child(if on { el() } else { spacer() });

    let sw = row()
        .role("switch")
        .checked(on)
        .min_h(20.0)
        .center_y()
        .focus_ring(2.0, 1.0, p.coral)
        .child(track);

    if disabled {
        sw.opacity(0.45).cursor(Cursor::NotAllowed).disabled(true)
    } else {
        sw.cursor(Cursor::Pointer).on_press(on_toggle)
    }
}

// Labels, keycaps, cards ----------------------------------------------------

/// A quiet uppercase pixel heading in `faint`. No coral dash.
pub fn section_label(label: &str, t: &StudioTheme) -> El {
    text(label.to_uppercase())
        .font(Type::PX_LABEL)
        .color(t.p.faint)
}

/// A keycap showing a chord in the platform's own glyphs.
pub fn keycap(chord: &str, t: &StudioTheme) -> El {
    row()
        .px(5.0)
        .h(18.0)
        .center()
        .radius(3.0)
        .fill(t.p.panel)
        .border(1.0, t.p.line)
        .child(text(format_chord(chord)).font(Type::PX).color(t.p.muted))
}

/// A plain card: 1 px `line` border, `card` fill, no shadow. Float it with `t.framed` when it
/// should lift.
pub fn card_surface(t: &StudioTheme, child: El) -> El {
    col()
        .radius(6.0)
        .fill(t.p.card)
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
    let mut stack = col().gap(8.0).items_end().w(320.0);

    for toast in toasts {
        let accent = match toast.tone {
            ToastTone::Info => p.sea,
            ToastTone::Success => p.ok,
            ToastTone::Error => p.danger,
        };
        let id = toast.id;
        let dismiss = on_dismiss.clone();

        let mut card = row()
            .key(format!("toast-{id}"))
            .w_full()
            .center_y()
            .fill(p.card)
            .border(1.0, p.frame)
            .box_shadow(t.hard_shadow())
            .radius(6.0)
            .child(el().w(4.0).h_full().fill(accent))
            .child(
                col()
                    .grow(1.0)
                    .py(9.0)
                    .pl(10.0)
                    .pr(6.0)
                    .gap(6.0)
                    .child(
                        text(toast.message.clone())
                            .font(Type::SMALL)
                            .color(p.ink),
                    ),
            );

        let mut trailing = col().center().py(9.0).pr(10.0).gap(6.0);
        if let Some((label, action)) = &toast.action {
            let act = action.clone();
            let on_action = on_action.clone();
            trailing = trailing.child(
                row()
                    .role("button")
                    .label(label.clone())
                    .cursor(Cursor::Pointer)
                    .px(7.0)
                    .h(20.0)
                    .center()
                    .radius(3.0)
                    .fill(p.coral_bg)
                    .border(1.0, p.coral)
                    .focus_ring(2.0, 1.0, p.coral)
                    .on_press(move |s: &mut S| on_action(s, act.clone()))
                    .child(
                        text(label.to_uppercase())
                            .font(Type::PX_LABEL)
                            .color(p.coral),
                    ),
            );
        }
        trailing = trailing.child(
            row()
                .role("button")
                .label("Dismiss")
                .cursor(Cursor::Pointer)
                .size(20.0, 20.0)
                .center()
                .radius(3.0)
                .hover(p.ink.alpha(0.08))
                .focus_ring(2.0, 1.0, p.coral)
                .on_press(move |s: &mut S| dismiss(s, id))
                .child(icon(&pixel_icons::CLOSE, 11.0).color(p.muted)),
        );

        card = card.child(trailing);
        stack = stack.child(card);
    }

    stack
}
