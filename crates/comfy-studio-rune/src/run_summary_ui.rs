//! What the next Generate will run, compared with the saved workflow: the small change
//! indicator by Generate and the details it opens, with Reset to saved and Run as saved.
//!
//! Everything here reads `StudioApp::effective_run_summary`, which is memoised on the
//! draft and graph revisions, so an idle frame only clones a small struct.

use crate::state::{EffectiveRunSummary, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::finish::Finish;
use comfy_core::types::ActionKind;
use rune::{Cursor, El, col, el, row, spacer, text};

/// Why Run as saved cannot start right now, if it cannot.
pub fn run_as_saved_blocker(s: &StudioApp, summary: &EffectiveRunSummary) -> Option<String> {
    if s.auto_queue {
        return Some("Turn off Generate forever to run the saved copy once.".into());
    }
    if !summary.saved_available {
        return Some(
            summary
                .saved_unavailable_reason
                .clone()
                .unwrap_or_else(|| "The saved copy cannot be replayed exactly.".into()),
        );
    }
    None
}

/// One short line naming what the next run uses: quality, then the finish when the
/// workflow offers one.
pub fn next_run_line(summary: &EffectiveRunSummary) -> String {
    let quality = summary.quality.label();
    if !summary.finish_available {
        return format!("{quality} quality");
    }
    match summary.finish {
        Finish::Off => format!("{quality} quality, no upscale"),
        f => format!("{quality} quality, {} finish", f.label().to_lowercase()),
    }
}

/// The change indicator: a faint "Saved" while the draft equals the saved workflow, an
/// accent "Edited" with the number of changed fields once it differs, and a warning when
/// the draft cannot run. A press opens the details. Only on Create, where a saved
/// workflow is the reference.
pub fn changes_chip(s: &StudioApp, t: &StudioTheme, summary: &EffectiveRunSummary) -> Option<El> {
    if s.action != ActionKind::Create || s.active_workflow().is_none() {
        return None;
    }
    let open = s.open_chip.as_deref() == Some("changes");
    let blocked = summary.blocked_reason.is_some();
    let n = summary.changed_fields.len();
    let unsaved = s.active_workflow().is_some_and(|w| s.baseline_for(w).is_none());
    let (label, help, fg, dot) = if blocked {
        (
            "Can't run".to_string(),
            summary.blocked_reason.clone().unwrap_or_default(),
            t.p.warn,
            Some(t.p.warn),
        )
    } else if unsaved {
        (
            "Unsaved".to_string(),
            "There is no saved copy of this workflow to compare with".to_string(),
            t.p.faint,
            None,
        )
    } else if summary.pristine {
        (
            "Saved".to_string(),
            "The next run matches the saved workflow".to_string(),
            t.p.faint,
            None,
        )
    } else {
        let names: Vec<&str> = summary.changed_fields.iter().map(|f| f.label()).collect();
        (
            if n > 0 { format!("Edited \u{00b7} {n}") } else { "Edited".to_string() },
            if names.is_empty() {
                "Changed from the saved workflow".to_string()
            } else {
                format!("Changed from saved: {}", names.join(", "))
            },
            t.p.accent_text,
            Some(t.p.accent_text),
        )
    };
    let mut chip = row()
        .key("chip-changes")
        .role("button")
        .label(format!("{label}. Changes from saved"))
        .help(help)
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(14.0)
        .cursor(Cursor::Pointer)
        .fill(if open { t.p.accent_bg } else { rune::Color::TRANSPARENT })
        .hover(if open { t.p.accent_bg } else { t.p.hover })
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .press_scale(0.96)
        .on_press(|s: &mut StudioApp| crate::composer::toggle_chip(s, "changes"));
    if let Some(c) = dot {
        chip = chip.child(el().size(6.0, 6.0).radius(3.0).fill(c));
    }
    Some(chip.child(text(label).font(Type::LABEL).color(if open { t.p.accent_text } else { fg })))
}

/// The details behind the indicator: which fields differ from the saved workflow, what
/// the next run uses, why it cannot run if it cannot, and the two ways back to the saved
/// copy. Run as saved is one run of the saved graph; the draft stays as it is.
pub fn changes_body(s: &StudioApp, t: &StudioTheme) -> El {
    let summary = s.effective_run_summary();
    let unsaved = s.active_workflow().is_some_and(|w| s.baseline_for(w).is_none());
    let mut body = col().key("changes-popover").w(300.0).gap(10.0);
    body = body.child(
        text(if unsaved {
            "No saved copy yet"
        } else if summary.pristine {
            "Matches the saved workflow"
        } else {
            "Changed from saved"
        })
            .font(Type::HEADING)
            .color(t.p.ink),
    );
    if let Some(why) = &summary.blocked_reason {
        body = body.child(
            text(why.clone())
                .key("changes-blocked")
                .font(Type::SMALL)
                .color(t.p.warn)
                .wrap(),
        );
    }
    if !summary.pristine && !unsaved {
        if summary.changed_fields.is_empty() {
            body = body.child(
                text("Disabled nodes or hidden inputs differ from the saved copy.")
                    .font(Type::SMALL)
                    .color(t.p.muted)
                    .wrap(),
            );
        } else {
            let mut fields = row().key("changes-fields").w_full().gap(4.0).flex_wrap();
            for f in &summary.changed_fields {
                fields = fields.child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .center_y()
                        .radius(11.0)
                        .fill(t.p.accent_bg)
                        .child(text(f.label()).font(Type::SMALL).color(t.p.accent_text)),
                );
            }
            body = body.child(fields);
        }
    }
    body = body.child(
        row()
            .key("changes-next-run")
            .w_full()
            .gap(6.0)
            .center_y()
            .child(text("Next run").font(Type::SMALL).color(t.p.muted))
            .child(spacer())
            .child(text(next_run_line(&summary)).font(Type::SMALL).color(t.p.ink)),
    );

    // The way back. A later pass adds restoring the previous draft here.
    let reset_blocker = s
        .active_workflow()
        .is_none_or(|w| s.baseline_for(w).is_none())
        .then(|| "There is no saved copy of this workflow yet.".to_string());
    let saved_blocker = run_as_saved_blocker(s, &summary);
    let reset = ui::button(
        "Reset to saved",
        ui::ButtonVariant::Secondary,
        ui::ButtonSize::Sm,
        reset_blocker.is_some() || summary.pristine,
        t,
        |s: &mut StudioApp| {
            if s.reset_to_saved() {
                s.open_chip = None;
            }
        },
    )
    .key("reset-to-saved")
    .help(
        reset_blocker
            .clone()
            .unwrap_or_else(|| "Put the prompt, nodes and settings back to the saved copy".into()),
    );
    let run_saved = ui::button(
        "Run as saved",
        ui::ButtonVariant::Secondary,
        ui::ButtonSize::Sm,
        saved_blocker.is_some(),
        t,
        |s: &mut StudioApp| {
            if s.run_as_saved(rune::scene_clock().now).is_ok() {
                s.open_chip = None;
            }
        },
    )
    .key("run-as-saved")
    .help(
        saved_blocker
            .clone()
            .unwrap_or_else(|| "One run of the saved graph at its saved seed".into()),
    );
    body = body.child(
        row()
            .w_full()
            .gap(6.0)
            .pt(2.0)
            .child(reset)
            .child(spacer())
            .child(run_saved),
    );
    body.child(
        text(saved_blocker.unwrap_or_else(|| {
            "Run as saved makes one picture from the saved graph and seed. Your draft stays.".into()
        }))
        .key("run-as-saved-note")
        .font(Type::SMALL)
        .color(t.p.muted)
        .wrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use comfy_core::models::Quality;

    fn summary() -> EffectiveRunSummary {
        EffectiveRunSummary {
            quality: Quality::Final,
            finish: Finish::Off,
            finish_available: false,
            changed_fields: vec![],
            pristine: true,
            saved_available: true,
            saved_unavailable_reason: None,
            blocked_reason: None,
        }
    }

    #[test]
    fn the_next_run_line_names_quality_and_only_an_offered_finish() {
        let mut s = summary();
        assert_eq!(next_run_line(&s), "Full quality");
        s.finish_available = true;
        assert_eq!(next_run_line(&s), "Full quality, no upscale");
        s.quality = Quality::Draft;
        s.finish = Finish::Upscale;
        assert!(next_run_line(&s).starts_with("Fast quality, "), "{}", next_run_line(&s));
    }
}
