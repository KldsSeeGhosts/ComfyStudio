//! What the next Generate will run, compared with the saved workflow: the small change
//! indicator by Generate and the details it opens, with Reset to saved and Run as saved.
//!
//! Everything here reads `StudioApp::effective_run_summary`, which is memoised on the
//! draft and graph revisions, so an idle frame only clones a small struct.

use crate::state::{EffectiveRunSummary, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{ActionKind, OutputMode, SeedMode};
use rune::{Cursor, El, ScrollSpec, col, el, row, spacer, text};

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

/// The seeds one Generate submits, as `submit_job` and `generate` assign them: a Fixed
/// seed with more than one run counts up inside the batch, and Increment, or a Fixed seed
/// under Generate forever, moves the draft seed past the batch after each Generate.
/// Returns the first and last seed of the batch and whether the next Generate continues
/// past it.
pub(crate) fn seed_plan(
    mode: SeedMode,
    seed: Option<i64>,
    count: u32,
    auto_queue: bool,
) -> Option<(Option<(i64, i64)>, bool)> {
    if mode == SeedMode::Random {
        return None;
    }
    let count = count.max(1);
    let continues = mode == SeedMode::Increment || auto_queue;
    let span = seed.map(|first| (first, first.saturating_add(i64::from(count) - 1)));
    Some((span, continues))
}

/// The seed row: what the next Generate actually submits.
fn seed_line(summary: &EffectiveRunSummary) -> String {
    seed_text(summary.seed_mode, summary.fixed_seed, summary.run_count, summary.auto_queue)
}

/// The seed row's words, shared with the Seed help on the panel and the composer.
pub(crate) fn seed_text(mode: SeedMode, seed: Option<i64>, count: u32, auto_queue: bool) -> String {
    let Some((span, continues)) = seed_plan(mode, seed, count, auto_queue) else {
        return "Random each run".into();
    };
    match (span, continues) {
        (Some((a, b)), false) if a == b => format!("Fixed {a}"),
        (Some((a, b)), false) => format!("{a} to {b}, one per run"),
        (Some((a, b)), true) if a == b => format!("{a}, then +1 each run"),
        (Some((a, b)), true) => format!("{a} to {b}, then counts up"),
        (None, false) if count <= 1 => "Fixed".into(),
        (None, _) => "Counts up each run".into(),
    }
}

/// The short seed label on the Seed rows: `Locked 11` only while every run gets that
/// seed, otherwise the span or `+1`.
pub(crate) fn seed_short(mode: SeedMode, seed: Option<i64>, count: u32, auto_queue: bool) -> String {
    match seed_plan(mode, seed, count, auto_queue) {
        None => "Random".into(),
        Some((Some((a, b)), false)) if a == b => format!("Locked {a}"),
        Some((Some((a, b)), false)) => format!("{a} to {b}"),
        Some((Some((a, _)), true)) => format!("{a} +1"),
        Some((None, _)) => String::new(),
    }
}

/// The output row, in the words the output control uses.
fn output_line(summary: &EffectiveRunSummary) -> String {
    match summary.output_mode {
        OutputMode::Workflow => "Workflow".into(),
        OutputMode::Save => "Save".into(),
        OutputMode::Preview => "Temp".into(),
    }
}

/// A LoRA strength without trailing zeros: 1, 0.8, 0.55.
fn strength_line(strength: f64) -> String {
    let text = format!("{strength:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One labelled row of the next-run details.
fn detail_row(t: &StudioTheme, label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted))
        .child(spacer())
        .child(text(value).font(Type::SMALL).color(t.p.ink))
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
/// the next run uses (quality, finish, seed, output and the LoRAs on), why it cannot
/// run if it cannot, and the ways back: Reset to saved discards draft edits, Run as
/// saved replays the saved graph once and leaves the draft, and Restore brings back
/// the draft kept from an earlier visit when there is one. Restore stays available
/// while the loaded draft matches saved, since the stash is a different draft.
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
    // What the next run uses, including the runtime preferences (seed mode and
    // output) that never count as draft edits on their own.
    let finish_line = if summary.finish_available {
        summary.finish.label().to_string()
    } else {
        "Not offered".into()
    };
    let mut next_run = col()
        .key("changes-next-run")
        .w_full()
        .gap(5.0)
        .child(text("Next run").font(Type::SMALL).color(t.p.muted))
        .child(detail_row(t, "Quality", format!("{} quality", summary.quality.label())))
        .child(detail_row(t, "Finish", finish_line))
        .child(detail_row(t, "Seed", seed_line(&summary)))
        .child(detail_row(t, "Output", output_line(&summary)));
    if !summary.active_loras.is_empty() {
        let mut loras = col().w_full().gap(3.0);
        for (name, strength) in &summary.active_loras {
            loras = loras.child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(
                        text(crate::composer::lora_label(name))
                            .font(Type::SMALL)
                            .color(t.p.ink)
                            .truncate()
                            .grow(1.0),
                    )
                    .child(
                        text(strength_line(*strength))
                            .font(Type::SMALL)
                            .color(t.p.muted),
                    ),
            );
        }
        next_run = next_run
            .child(text("LoRAs on").font(Type::SMALL).color(t.p.muted))
            .child(
                col()
                    .key("changes-loras")
                    .w_full()
                    .min_h(0.0)
                    .max_h(96.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(loras),
            );
    }
    body = body.child(next_run);

    // The way back. Restore is separate from Reset: it replaces the loaded
    // draft with the one kept from an earlier visit, even when the loaded
    // draft itself matches saved and Reset has nothing to undo.
    if s.has_stashed_draft() {
        let restore = ui::button(
            "Restore earlier draft",
            ui::ButtonVariant::Secondary,
            ui::ButtonSize::Sm,
            false,
            t,
            |s: &mut StudioApp| {
                if s.restore_stashed_draft() {
                    s.open_chip = None;
                }
            },
        )
        .key("restore-earlier-draft")
        .help(
            "Bring back the edits kept from your last visit to this workflow, replacing \
             the draft now loaded. Reset to saved instead discards edits."
                .to_string(),
        );
        body = body.child(
            col()
                .key("changes-restore")
                .w_full()
                .gap(5.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.0)
                        .child(text("Earlier draft").font(Type::SMALL).color(t.p.muted))
                        .child(spacer())
                        .child(restore),
                )
                .child(
                    text("Edits kept aside when you left this workflow earlier. Restoring \
                          replaces the draft now loaded, Fast and Finish choices included.")
                        .font(Type::SMALL)
                        .color(t.p.muted)
                        .wrap(),
                ),
        );
    }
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
            .unwrap_or_else(|| {
                "One run of the saved graph at its saved seed. It may make more than one picture."
                    .into()
            }),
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
            "Run as saved queues one run of the saved graph at its saved seed. That run \
             may make more than one picture. Your draft stays."
                .into()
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
    use comfy_core::finish::Finish;
    use comfy_core::models::Quality;

    fn summary() -> EffectiveRunSummary {
        EffectiveRunSummary {
            quality: Quality::Final,
            finish: Finish::Off,
            finish_available: false,
            seed_mode: SeedMode::Random,
            fixed_seed: None,
            run_count: 1,
            auto_queue: false,
            output_mode: OutputMode::Workflow,
            active_loras: vec![],
            changed_fields: vec![],
            pristine: true,
            saved_available: true,
            saved_unavailable_reason: None,
            blocked_reason: None,
        }
    }

    #[test]
    fn the_detail_lines_name_the_actual_seed_output_and_strengths() {
        let mut s = summary();
        assert_eq!(seed_line(&s), "Random each run");
        assert_eq!(output_line(&s), "Workflow");
        s.seed_mode = SeedMode::Fixed;
        assert_eq!(seed_line(&s), "Fixed");
        s.fixed_seed = Some(424242);
        assert_eq!(seed_line(&s), "Fixed 424242");
        s.seed_mode = SeedMode::Increment;
        assert_eq!(seed_line(&s), "424242, then +1 each run");
        s.output_mode = OutputMode::Save;
        assert_eq!(output_line(&s), "Save");
        s.output_mode = OutputMode::Preview;
        assert_eq!(output_line(&s), "Temp");
        assert_eq!(strength_line(1.0), "1");
        assert_eq!(strength_line(0.8), "0.8");
        assert_eq!(strength_line(0.55), "0.55");
    }
}
