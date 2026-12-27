use crate::controls::{format_num, labeled_switch, shorten_model_name, step_button};
use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::capabilities::ModelFamily;
use comfy_core::tags::{adjust_prompt_weight, category_name, format_count};
use comfy_core::types::ActionKind;
use comfy_core::types::{Control, ControlKind, SeedMode};
use comfy_core::workflows::lora_choices;
use rune::{
    Color, Cursor, El, IntoPressHandler, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row,
    scene_clock, spacer, text,
};
use rune_kit::{Placement, TextInput, popover, scrim};
use serde_json::{Value, json};

/// The same explicit action in the dock and the floating settings menu.
pub(crate) fn interrupt_button(t: &StudioTheme) -> El {
    ui::button_icon(
        &icons::RERUN,
        "Interrupt and generate",
        ui::ButtonVariant::Secondary,
        ui::ButtonSize::Md,
        false,
        t,
        |s: &mut StudioApp| {
            s.open_chip = None;
            s.interrupt_and_generate(scene_clock().now);
        },
    )
    .key("settings-interrupt-generate")
    .help("Stop your queued runs and generate with the current settings")
    .w_full()
}

/// Esc while typing: close the tag suggestions if they show, else drop focus. Runs on the
/// field before the viewer's modal sees the key, so the first Esc never closes the viewer.
pub fn field_escape(s: &mut StudioApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    if !s.current_tag_suggestions().is_empty() {
        s.tags_dismissed = true;
    } else {
        // An empty Avoid field folds away on Esc; one with text keeps showing.
        if s.negative_edit.focused && s.negative_edit.text.trim().is_empty() {
            s.show_negative = false;
        }
        tx.blur();
    }
    true
}

/// Whether the active workflow has a negative prompt the Avoid field can edit.
pub(crate) fn has_negative(s: &StudioApp) -> bool {
    s.active_workflow()
        .is_some_and(|w| comfy_core::workflows::negative_prompt_text(&w.prompt).is_some())
}

pub(crate) fn new_prompt_button(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    if !s.creating_image() {
        return None;
    }
    Some(
        ui::button(
            "New prompt",
            ui::ButtonVariant::Ghost,
            ui::ButtonSize::Sm,
            false,
            t,
            StudioApp::new_prompt,
        )
        .key("new-prompt")
        .focusable(true)
        .press_on_return()
        .help("Start with this workflow's tags and saved Avoid text"),
    )
}

/// The floating composer under the stage: one calm pill holding the prompt, a quiet row of
/// ghost controls and the round Generate button. Returns the pill and, when a popover is
/// open, the overlay to mount in the layer vec.
pub fn build_composer(s: &StudioApp, t: &StudioTheme) -> (El, Option<El>) {
    let k = &t.kit;
    let suggestions = s.current_tag_suggestions();
    let focused = s.prompt_edit.focused || s.negative_edit.focused;
    let mut popups: Vec<El> = Vec::new();

    // One floating surface with large corners. An accent ring shows only while a prompt
    // field has focus; nothing else signals focus.
    let deck = col()
        .key("prompt-composer")
        .w_full()
        .max_w(880.0)
        .min_w(0.0)
        .pl(12.0)
        .pr(10.0)
        .py(10.0)
        .gap(8.0)
        .radius(22.0)
        // Frosted glass: the feed scrolls under the bar blurred, so images stay readable
        // as colour while the prompt stays legible. One blur per frame from here.
        .backdrop_blur(22.0)
        .fill(t.p.floating.alpha(0.8))
        .box_shadow(t.large_shadow());
    // No hairline at rest; while a prompt field has focus a soft accent ring shows it.
    let deck = if focused {
        deck.border(1.0, t.p.accent_text.alpha(0.5))
    } else {
        t.edge(deck)
    };
    let mut deck = deck
        .on_layout(|s: &mut StudioApp, r: [f32; 4]| s.composer_width = r[2]);
    let src = s.source.as_ref().and_then(|id| s.take(id));
    // With an image attached, one slim strip says what it's for: the picture, the four
    // things it can become, and a way back to plain Create. Without one there is no strip.
    if let Some(r) = src {
        let id = r.id.clone();
        let mut tabs = row()
            .key("composer-actions")
            .w_full()
            .h(44.)
            .center_y()
            .gap(4.)
            .child(
                crate::compare::media(s, r, t, rune::SurfaceFit::Fill)
                    .key("composer-source-thumb")
                    .role("button")
                    .label("Open the source")
                    .size(40., 40.)
                    .radius(10.)
                    .clip_rounded(10.)
                    .cursor(Cursor::Pointer)
                    .press_scale(0.94)
                    .transition(rune::Transition::scale(0.8).combined(rune::Transition::opacity()))
                    .on_press(move |s: &mut StudioApp, tx: &mut Tx| {
                        s.select_result(&id);
                        crate::viewer::open_fullscreen_viewer(s, tx)
                    }),
            )
            .child(el().w(4.));
        for a in ActionKind::ALL.into_iter().filter(|a| a.needs_source()) {
            let blocker = s.action_blocker(a, r);
            let (fg, bg) = t.tint(a);
            let active = a == s.action;
            let id = r.id.clone();
            let mut tab = row()
                .role("button")
                .label(a.label())
                .h(28.)
                .px(10.)
                .center()
                .gap(5.)
                .radius(14.)
                .fill(if active { bg } else { Color::TRANSPARENT })
                .hover(if active { bg } else { t.p.hover })
                .focus_ring(2., 2., t.p.accent_text)
                .child(icon(icons::action(a), 14.).color(if active { fg } else { t.p.muted }));
            if s.composer_width == 0. || s.composer_width >= 520. {
                tab = tab.child(text(a.label()).font(Type::LABEL).color(if active {
                    fg
                } else {
                    t.p.muted
                }))
            }
            tabs = tabs.child(if let Some(why) = blocker {
                tab.disabled(true).opacity(0.4).help(why)
            } else {
                tab.cursor(Cursor::Pointer)
                    .press_scale(0.96)
                    .on_press(move |s: &mut StudioApp| s.arm_action(a, &id, false))
            });
        }
        tabs = tabs.child(spacer());
        let mut source_problem = None;
        if let Some((status, retry)) = s.source_status() {
            let label = text(status.to_owned()).font(Type::SMALL).color(t.p.muted);
            if retry {
                source_problem = Some(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.)
                        .child(label.min_w(0.).grow(1.).wrap())
                        .child(
                            ui::button(
                                "Try again",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Sm,
                                false,
                                t,
                                |s: &mut StudioApp| s.prepare_source(false),
                            )
                            .key("source-retry"),
                        ),
                );
            } else {
                tabs = tabs.child(label);
            }
        }
        tabs = tabs.child(
            ui::icon_button(
                &icons::CLOSE,
                "Back to Create (Esc)",
                false,
                false,
                t,
                StudioApp::detach_source,
            )
            .key("source-detach"),
        );
        let source_bar = if let Some(problem) = source_problem {
            col().w_full().child(tabs).child(problem)
        } else {
            el().w_full().child(tabs)
        };
        deck = deck.child(
            source_bar
                .key("composer-source")
                .transition(rune::Transition::offset(0., 6.).combined(rune::Transition::opacity())),
        )
    }

    // 1. Tag suggestions: a quiet row of soft pills just above the field being typed in.
    let mut tag_strip = (!suggestions.is_empty()).then(|| tag_row(s, t, &suggestions));
    let avoid_tags = s.tag_field() == Some(crate::state::TagField::Avoid);
    if !avoid_tags && let Some(strip) = tag_strip.take() {
        deck = deck.child(strip);
    }

    // 2. The prompt is the only loud thing: Inter 16, one row when empty, growing to six.
    let pos_input = rune::text_input(&s.prompt_edit, Type::PROMPT)
        .w_full()
        .color(t.p.ink)
        .placeholder(
            match s.action {
                ActionKind::Edit => "Describe the change",
                ActionKind::Animate => "Describe the motion",
                _ => "Describe what you want to see",
            },
            t.p.faint,
        )
        .caret(t.p.accent_text, k.selection())
        .on_edit(|s: &mut StudioApp| &mut s.prompt_edit)
        // A pasted screenshot or copied image file becomes a take, not text.
        .on_input_paste(|s: &mut StudioApp, content, _| s.paste_images(content))
        .on_input_change(|s: &mut StudioApp, _| tags_follow_typing(s))
        .on_input_key(|s: &mut StudioApp, ev, tx| {
            if field_escape(s, ev, tx) {
                return true;
            }
            if let Some(handled) = tag_keys(s, ev, tx) {
                return handled;
            }
            if run_keys(s, ev) || workflow_step_keys(s, ev) {
                return true;
            }
            if (ev.mods.cmd || ev.mods.ctrl) && (ev.key == Key::Up || ev.key == Key::Down) {
                let delta = if ev.key == Key::Up { 0.1 } else { -0.1 };
                let caret = s.prompt_edit.focus.min(s.prompt_edit.text.len());
                let (text, caret) = adjust_prompt_weight(&s.prompt_edit.text, caret, delta);
                s.prompt_edit.replace_text(&text);
                s.prompt_edit.focus = caret;
                s.prompt_edit.anchor = caret;
                s.sync_prompt_edits_to_workflow();
                return true;
            }
            if ev.mods.alt && (ev.key == Key::Up || ev.key == Key::Down) {
                s.step_prompt_history(if ev.key == Key::Up { -1 } else { 1 });
                return true;
            }
            false
        })
        .label("Prompt")
        .key("positive-prompt-field");

    let has_prompt = s
        .active_workflow()
        .is_some_and(|w| comfy_core::workflows::primary_prompt_target(&w.prompt).is_some());
    let mut prompt_row = row().key("prompt-row").w_full().items_start().gap(10.);
    if src.is_none() {
        // Bring in an image of your own: it becomes a take you can edit, vary or animate.
        let adding = s.imports_pending > 0;
        prompt_row = prompt_row.child(
            row()
                .key("chip-add-image")
                .role("button")
                .label("Add an image")
                .help("Add an image, or drop or paste one".to_string())
                .size(40., 40.)
                .center()
                .radius(12.)
                .border(1., t.p.line_strong)
                .hover(t.p.hover)
                .cursor(Cursor::Pointer)
                .press_scale(0.94)
                .focus_ring(2., 2., t.p.accent_text)
                .on_press(rune::TxHandler::any(StudioApp::pick_images))
                .child(if adding {
                    rune_kit::Spinner::new().size(14.).color(t.p.muted).build(k)
                } else {
                    icon(&icons::PLUS, 16.).color(t.p.muted)
                }),
        );
    }
    if has_prompt {
        prompt_row = prompt_row.child(
            el().key("prompt-field")
                .grow(1.)
                .min_w(0.)
                .pt(8.)
                .child(rune::auto_grow(pos_input, 1, 6).px(2.0)),
        );
        if s.action == ActionKind::Create && !s.viewer_fullscreen && !s.inspect {
            prompt_row = prompt_row.child(el().pt(6.).child(crate::sheet_view::open_button(t)));
        }
        if let Some(button) = new_prompt_button(s, t) {
            prompt_row = prompt_row.child(el().pt(6.0).child(button));
        }
    } else {
        prompt_row = prompt_row.child(
            text("This workflow has no prompt")
                .font(Type::BODY)
                .color(t.p.faint)
                .grow(1.)
                .pt(10.),
        )
    }
    // Generate forever sits by Generate on Create, and wherever it is still on, so it can
    // always be turned off.
    if s.action == ActionKind::Create || s.auto_queue {
        let enabled = s.run_disabled().is_none() && go_ready(s);
        prompt_row = prompt_row.child(forever_button(s, t, enabled, false));
    }
    deck = deck.child(prompt_row.child(go_button(s, t)));

    let has_negative = has_negative(s);
    if s.show_negative && has_negative {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Things to leave out", t.p.faint)
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_input_change(|s: &mut StudioApp, _| tags_follow_typing(s))
            .on_input_key(|s: &mut StudioApp, ev, tx| {
                if field_escape(s, ev, tx) {
                    return true;
                }
                if let Some(handled) = tag_keys(s, ev, tx) {
                    return handled;
                }
                if run_keys(s, ev) || workflow_step_keys(s, ev) {
                    return true;
                }
                if (ev.mods.cmd || ev.mods.ctrl) && (ev.key == Key::Up || ev.key == Key::Down) {
                    let delta = if ev.key == Key::Up { 0.1 } else { -0.1 };
                    let caret = s.negative_edit.focus.min(s.negative_edit.text.len());
                    let (text, caret) = adjust_prompt_weight(&s.negative_edit.text, caret, delta);
                    s.negative_edit.replace_text(&text);
                    s.negative_edit.focus = caret;
                    s.negative_edit.anchor = caret;
                    s.sync_prompt_edits_to_workflow();
                    return true;
                }
                false
            })
            .label("Avoid")
            .key("negative-prompt-field");

        if let Some(strip) = tag_strip.take() {
            deck = deck.child(el().w_full().pl(50.0).child(strip));
        }
        deck = deck.child(
            row()
                .key("negative-row")
                .w_full()
                .items_start()
                .gap(10.0)
                .pl(50.0)
                .transition(rune::Transition::offset(0., -4.).combined(rune::Transition::opacity()))
                .child(text("Avoid").font(Type::SMALL).color(t.p.faint).pt(3.))
                .child(
                    el().grow(1.)
                        .min_w(0.)
                        .child(rune::auto_grow(neg_input, 1, 4).px(2.0)),
                ),
        );
    }

    // 4. The one control row: ghost buttons on the leading edge, a flexible gap, Stop while
    // the queue is live and the coral Generate circle on the trailing edge.
    let wf = s.active_workflow();
    let controls = wf.as_ref().map(|w| s.controls(w)).unwrap_or_default();

    let model_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"));
    let width_ctrl = controls.iter().find(|c| c.key == "width");
    let height_ctrl = controls.iter().find(|c| c.key == "height");
    let steps_ctrl = controls.iter().find(|c| c.key == "steps");
    let cfg_ctrl = controls.iter().find(|c| c.key == "cfg");
    let seed_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"));

    // At narrow widths the names truncate harder and the LoRA and aspect labels hide,
    // so the ratio and LoRA strength stay in view at the 920 px minimum window.
    // The bar's laid out width from the last frame, else the width its layout reported.
    let bar_w = rune::memo::window_layout_with("prompt-composer", |[_, _, w, _]| w)
        .filter(|w| *w > 0.0)
        .unwrap_or(s.composer_width);
    let narrow = bar_w > 0.0 && bar_w < 760.0;
    let mut leading = row().min_w(0.0).gap(4.0).center_y();
    // The workflow, by name, opens the one searchable chooser. The model file is its own
    // chip: picking one changes only the model.
    {
        let is_open = matches!(s.open_chip.as_deref(), Some("workflow" | "quick-more"));
        let preset = wf
            .as_ref()
            .map_or_else(|| "Pick a workflow".to_string(), |w| s.preset_name(w));
        let fg = if is_open { t.p.accent_text } else { t.p.ink };
        leading = leading.child(
            ghost_button(t, "chip-workflow", &format!("Workflow: {preset}"), is_open, |s: &mut StudioApp| {
                toggle_chip(s, "workflow");
            })
            .min_w(0.0)
            .help(format!("{preset}. Search and switch workflows"))
            .child(
                text(preset)
                    .font(Type::LABEL)
                    .color(fg)
                    .max_w(if narrow { 130. } else { 200. })
                    .truncate(),
            )
            .child(icon(&icons::CHEVRON_DOWN, 11.).color(t.p.faint)),
        );
    }
    if let Some(mc) = model_ctrl {
        let is_open = matches!(s.open_chip.as_deref(), Some("model" | "model-only"));
        let missing = s.run_disabled() == Some("Pick a model");
        let full = mc.value.as_str().unwrap_or("Model").to_string();
        let name = if missing {
            "Pick a model".to_string()
        } else {
            mc.value.as_str().map(shorten_model_name).unwrap_or_else(|| "Model".into())
        };
        let fg = if missing {
            t.p.warn
        } else if is_open {
            t.p.accent_text
        } else {
            t.p.muted
        };
        leading = leading.child(
            ghost_button(t, "chip-model", &format!("Model: {full}"), is_open, |s: &mut StudioApp| {
                toggle_chip(s, "model-only");
            })
            .min_w(0.0)
            .help(format!("{full}. Pick the model file"))
            .child(icon(&icons::MODELS, 13.).color(fg))
            .child(
                text(name)
                    .font(Type::LABEL)
                    .color(fg)
                    .max_w(if narrow { 72. } else { 130. })
                    .truncate(),
            ),
        );
    }
    // The workflow's LoRAs, one press from their switches.
    if let Some(chip) = lora_chip(s, t, narrow) {
        leading = leading.child(chip);
    }

    if s.action == ActionKind::Create && (width_ctrl.is_some() || height_ctrl.is_some()) {
        let w = width_ctrl
            .as_ref()
            .and_then(|c| c.value.as_i64())
            .unwrap_or(1024);
        let h = height_ctrl
            .as_ref()
            .and_then(|c| c.value.as_i64())
            .unwrap_or(1024);
        let is_open = s.open_chip.as_deref() == Some("size");
        // A tiny outlined rectangle drawn at the current ratio, with the ratio text when it
        // fits.
        let (rw, rh) = aspect_box(w, h);
        let fg = if is_open { t.p.accent_text } else { t.p.ink };
        leading = leading.child(
            ghost_button(t, "chip-size", "Size", is_open, |s: &mut StudioApp| {
                toggle_chip(s, "size")
            })
            .child(el().size(rw * 0.8, rh * 0.8).radius(1.5).border(1.25, fg))
            // The ratio is worth its few pixels; it hides only on a very narrow bar.
            .child(if bar_w > 0.0 && bar_w < 600.0 {
                el()
            } else {
                text(aspect_label(w, h, s.active_family())).font(Type::LABEL).color(fg)
            }),
        );
    }

    if let Some(w) = wf.as_ref() {
        let slots = comfy_core::capabilities::action_controls(s.action, &w.prompt, &controls);
        let chip = match s.action {
            ActionKind::Vary => slots.strength.map(|c| {
                (
                    "strength",
                    format!("Strength {:.2}", c.value.as_f64().unwrap_or(0.55)),
                )
            }),
            ActionKind::Animate => slots.frames.zip(slots.fps).map(|(n, f)| {
                (
                    "length",
                    format!(
                        "{:.1} s",
                        n.value.as_f64().unwrap_or(121.) / f.value.as_f64().unwrap_or(24.).max(1.)
                    ),
                )
            }),
            ActionKind::Upscale => slots.scale.map(|c| {
                let factor = slots
                    .upscale_model
                    .and_then(|m| m.value.as_str())
                    .and_then(|name| name.rsplit(['\\', '/']).next())
                    .and_then(|name| name.get(..2))
                    .and_then(|prefix| prefix.strip_suffix(['x', 'X']))
                    .and_then(|digit| digit.parse::<f64>().ok())
                    .unwrap_or(1.);
                (
                    "scale",
                    format!("{}×", format_num(c.value.as_f64().unwrap_or(1.) * factor)),
                )
            }),
            _ => None,
        };
        if let Some((id, value)) = chip {
            let open = s.open_chip.as_deref() == Some(id);
            leading = leading.child(
                ghost_button(
                    t,
                    &format!("chip-{id}"),
                    &value,
                    open,
                    move |s: &mut StudioApp| toggle_chip(s, id),
                )
                .child(text(value).font(Type::NUM).color(if open {
                    t.p.accent_text
                } else {
                    t.p.ink
                })),
            )
        }
    }
    // Images per run lives in Advanced; the chip shows only while it is above one.
    if s.batch_runs > 1
        && matches!(
            s.action,
            ActionKind::Create | ActionKind::Vary | ActionKind::Edit
        )
    {
        leading = leading.child(
            ghost_button(
                t,
                "batch-runs-cycle",
                &format!("Batch size {}", s.batch_runs),
                s.batch_runs > 1,
                |s: &mut StudioApp| {
                    s.batch_runs = match s.batch_runs {
                        1 => 2,
                        2 => 4,
                        _ => 1,
                    };
                    if s.action == ActionKind::Vary {
                        s.vary_count = s.batch_runs
                    }
                },
            )
            .help("Images per run".to_string())
            .child(
                text(format!("\u{00d7}{}", s.batch_runs))
                    .font(Type::NUM)
                    .color(if s.batch_runs > 1 {
                        t.p.accent_text
                    } else {
                        t.p.ink
                    }),
            ),
        );
    }
    // Upscale: a Create run can end with a 4x upscale, or a 2x refine, so one job makes
    // the finished picture. Each press steps to the next; the choice is kept per workflow.
    let summary = s.effective_run_summary();
    if let Some(w) = wf.as_ref().filter(|_| summary.finish_available) {
        use comfy_core::finish::Finish;
        let finish = summary.finish;
        let on = finish != Finish::Off;
        let model = s.finish_upscaler(w).unwrap_or_default();
        let model = model.rsplit_once('.').map_or(model.as_str(), |(m, _)| m).to_string();
        let help = match finish {
            Finish::Off => format!("Upscale is off. Press to finish each picture 4× with {model}"),
            Finish::Upscale => format!("Each picture is finished 4× with {model}. Press for 2× refined"),
            Finish::Refine => format!(
                "Each picture goes 4× with {model}, back to 2×, then gets a light pass to redraw fine detail"
            ),
        };
        let mut chip = ghost_button(
            t,
            "chip-upscale",
            &format!("Upscale {}", finish.label()),
            on,
            |s: &mut StudioApp| s.cycle_finish(),
        )
        .help(help)
        .child(icon(&icons::UPSCALE, 14.).color(if on { t.p.accent_text } else { t.p.muted }));
        if on {
            chip = chip.child(text(finish.label()).font(Type::LABEL).color(t.p.accent_text));
        }
        leading = leading.child(chip);
    }
    // Fast or Full. Fast lowers the sampler steps for this run only, so a quick look
    // and the keeper share one workflow. The choice lives in Advanced; the row shows it
    // only while the next run is Fast, with both halves so it reads as a choice.
    if let Some(sc) = steps_ctrl.filter(|_| summary.quality == comfy_core::models::Quality::Draft) {
        use comfy_core::models::Quality;
        let full_steps = sc.value.as_u64().unwrap_or(0);
        let fast_steps = wf
            .as_ref()
            .map(|w| comfy_core::models::profile(s.capabilities(w).family).draft_steps as u64)
            .unwrap_or(12)
            .min(full_steps.max(1));
        let mut seg = row()
            .key("chip-quality")
            .role("group")
            .label(format!("Quality {}", summary.quality.label()))
            .h(30.0)
            .padding(2.0)
            .gap(2.0)
            .center_y()
            .radius(15.0)
            .fill(t.p.hover)
            .help(format!(
                "Fast uses {fast_steps} steps for quick ideas. Full uses all {full_steps}."
            ));
        for q in [Quality::Draft, Quality::Final] {
            let on = summary.quality == q;
            seg = seg.child(
                row()
                    .key(format!("quality-{}", q.label().to_lowercase()))
                    .role("button")
                    .label(q.label())
                    .h_full()
                    .px(10.0)
                    .center()
                    .radius(13.0)
                    .cursor(Cursor::Pointer)
                    .fill(if on { t.p.raised } else { Color::TRANSPARENT })
                    .on_press(move |s: &mut StudioApp| s.set_quality(q))
                    .child(
                        text(q.label())
                            .font(Type::LABEL)
                            .color(if on { t.p.ink } else { t.p.muted }),
                    ),
            );
        }
        leading = leading.child(seg);
    }
    // A locked seed makes the same picture every run, so it always shows, with a way out.
    if s.seed_mode != SeedMode::Random && seed_ctrl.is_some() {
        let seed = seed_ctrl.and_then(|c| c.value.as_i64());
        let count = s.batch_runs.max(1);
        // The label names what Generate submits: one locked seed, a batch counting up
        // from it, or a seed that moves on after each Generate.
        let short = crate::run_summary_ui::seed_short(s.seed_mode, seed, count, s.auto_queue);
        let label = format!("Seed {}", short.strip_prefix("Locked ").unwrap_or(&short));
        let detail = crate::run_summary_ui::seed_text(s.seed_mode, seed, count, s.auto_queue);
        leading = leading.child(
            ghost_button(t, "chip-seed", "Seed locked", true, |s: &mut StudioApp| {
                toggle_chip(s, "settings")
            })
            .help(format!("Seed {detail}. Press × for a new seed each run"))
            .child(icon(&icons::SEED, 13.).color(t.p.accent_text))
            .child(
                text(label)
                    .font(Type::NUM)
                    .color(t.p.accent_text)
                    .max_w(130.)
                    .truncate(),
            )
            .child(
                row()
                    .key("chip-seed-unlock")
                    .role("button")
                    .label("New seed each run")
                    .size(18., 18.)
                    .center()
                    .radius(9.)
                    .hover(t.p.accent_text.alpha(0.16))
                    .cursor(Cursor::Pointer)
                    .on_press(StudioApp::unlock_seed)
                    .child(icon(&icons::CLOSE, 10.).color(t.p.accent_text)),
            ),
        );
    }
    // The LoRA chip shows LoRAs now, so the settings button carries no mark for them.
    let settings_open = s.open_chip.as_deref() == Some("settings");
    let settings_icon =
        row()
            .center_y()
            .child(icon(&icons::FILTER, 15.0).color(if settings_open {
                t.p.accent_text
            } else {
                t.p.muted
            }));
    let settings_btn = ghost_button(
        t,
        "chip-settings",
        "Advanced",
        settings_open,
        |s: &mut StudioApp| toggle_chip(s, "settings"),
    )
    .help("Advanced: sampling, seed, Avoid and every control".to_string())
    .child(settings_icon);
    // Advanced stays in view on the trailing side; the leading chips may scroll.
    let advanced = settings_btn;
    // Feed host only: the panel toggle lives in the chip row (brief 3.1). In Single
    // it is the capsule button; in the Viewer it is the / button.
    if s.page == crate::state::Page::Studio && !s.single_view && !s.viewer_fullscreen {
        leading = leading.child(
            ui::icon_button(
                &icons::SIDEBAR,
                &format!(
                    "Show or hide the panel ({})",
                    crate::shortcuts::format_chord("mod+.")
                ),
                s.panel_feed,
                false,
                t,
                |s: &mut StudioApp| crate::panel::toggle_panel(s, crate::viewer::Host::Feed),
            )
            .key("panel-toggle"),
        );
    }

    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let queued = s.queue.len();
    let busy = is_running || queued > 0;

    let mut control_row = row()
        .w_full()
        .h(30.0)
        .gap(4.0)
        .center_y()
        .child(leading.scroll_x().grow(1.).min_w(0.))
        .child(advanced);
    if let Some(chip) = crate::run_summary_ui::changes_chip(s, t, &summary) {
        control_row = control_row.child(chip);
    }

    if busy {
        control_row = control_row.child(
            row()
                .key("stop-button")
                .role("button")
                .label("Stop")
                .help(if queued > 1 {
                    format!("Stop all {queued}")
                } else {
                    "Stop".into()
                })
                .h(28.)
                .px(10.)
                .gap(6.)
                .center_y()
                .radius(14.)
                .fill(t.p.danger.alpha(0.1))
                .hover(t.p.danger.alpha(0.18))
                .cursor(Cursor::Pointer)
                .press_scale(0.95)
                .transition(rune::Transition::scale(0.9).combined(rune::Transition::opacity()))
                .on_press(|s: &mut StudioApp| s.stop_runs())
                .child(el().size(8., 8.).radius(2.).fill(t.p.danger))
                .child(
                    text(if queued > 1 {
                        format!("Stop {queued}")
                    } else {
                        "Stop".into()
                    })
                    .font(Type::LABEL)
                    .color(t.p.danger),
                ),
        );
    }
    deck = deck.child(control_row);

    // The open popover. Model and size keep their own surfaces; everything else moved into
    // the single settings popover.
    if let Some(ref open_id) = s.open_chip {
        mount_chip_popover(
            s,
            t,
            open_id,
            model_ctrl,
            width_ctrl,
            height_ctrl,
            steps_ctrl,
            cfg_ctrl,
            seed_ctrl,
            &controls,
            wf,
            false,
            &mut popups,
        );
    }

    let overlay = if popups.is_empty() {
        None
    } else {
        Some(
            el().key("composer-overlays")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .children(popups),
        )
    };
    (deck, overlay)
}

/// The width and height of the little outlined rectangle on the aspect button, at most
/// 18 px on its long edge.
/// The chip popovers for the Create panel: the same surfaces the floating composer
/// mounts, anchored to the panel rows that opened them (brief 3.3).
pub fn build_panel_popovers(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    let wf = s.active_workflow();
    let controls = wf.as_ref().map(|w| s.controls(w)).unwrap_or_default();
    let model_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"));
    let width_ctrl = controls.iter().find(|c| c.key == "width");
    let height_ctrl = controls.iter().find(|c| c.key == "height");
    let steps_ctrl = controls.iter().find(|c| c.key == "steps");
    let cfg_ctrl = controls.iter().find(|c| c.key == "cfg");
    let seed_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"));
    let mut popups: Vec<El> = Vec::new();
    if let Some(open_id) = s.open_chip.clone() {
        mount_chip_popover(
            s,
            t,
            &open_id,
            model_ctrl,
            width_ctrl,
            height_ctrl,
            steps_ctrl,
            cfg_ctrl,
            seed_ctrl,
            &controls,
            wf,
            true,
            &mut popups,
        );
    }
    if popups.is_empty() {
        None
    } else {
        Some(
            el().key("composer-overlays")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .children(popups),
        )
    }
}

pub(crate) fn aspect_box(w: i64, h: i64) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w >= h {
        (18.0, (18.0 * h / w).max(8.0))
    } else {
        ((18.0 * w / h).max(8.0), 18.0)
    }
}

/// The ratio text on the aspect button: a named preset when the size matches one, else the
/// raw dimensions.
pub(crate) fn aspect_label(w: i64, h: i64, family: ModelFamily) -> String {
    for (name, pw, ph) in size_presets(w, h, family) {
        if w == pw && h == ph {
            return name.to_string();
        }
    }
    format!("{w} \u{00d7} {h}")
}

/// The aspect presets at about the current size's pixel count, so a model that works
/// at 4 MP or 16 MP (MiniMax H3-Image) keeps its size when the shape changes. Near
/// 1 MP they are the usual SDXL sizes. A family with its own native shape (Krea 2) gets
/// its own presets near its native area. Edges stay multiples of 32.
pub(crate) fn size_presets(w: i64, h: i64, family: ModelFamily) -> [(&'static str, i64, i64); 5] {
    if let Some(native) = comfy_core::models::native_presets(family)
        && let Some((area, _)) = comfy_core::models::native_area(family)
        && (0.7..1.4).contains(&((w.max(1) * h.max(1)) as f64 / area as f64))
    {
        return native.map(|(name, pw, ph)| (name, i64::from(pw), i64::from(ph)));
    }
    let base = [
        ("1:1", 1024, 1024),
        ("3:4", 896, 1152),
        ("4:3", 1152, 896),
        ("16:9", 1344, 768),
        ("9:16", 768, 1344),
    ];
    let k = ((w.max(1) * h.max(1)) as f64 / (1024.0 * 1024.0)).sqrt();
    if (0.85..1.2).contains(&k) {
        return base;
    }
    base.map(|(name, pw, ph)| {
        let snap = |v: i64| (((v as f64 * k) / 32.0).round() as i64 * 32).max(256);
        (name, snap(pw), snap(ph))
    })
}

/// A quiet control-row button: transparent at rest, a `line`-toned hover fill, rounded
/// 10 px corners, Inter 13 `muted` text. The caller adds the icon and text children.
/// A soft pill in the prompt bar: tinted when it is open or on, a shade darker under the
/// pointer, and a small give when pressed.
pub(crate) fn ghost_button<M>(
    t: &StudioTheme,
    key: &str,
    label: &str,
    active: bool,
    on_click: impl IntoPressHandler<M>,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(14.0)
        .fill(if active {
            t.p.accent_bg
        } else {
            t.p.ink.alpha(0.05)
        })
        .hover(if active {
            t.p.accent_bg.mix(t.p.accent_text, 0.08)
        } else {
            t.p.ink.alpha(0.1)
        })
        .press_scale(0.96)
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(on_click)
}

/// The round Generate button at the end of the prompt. It says the action's name when an
/// image is attached, so "Vary" or "Animate" is never a guess.
/// Whether the server is there to take a run.
pub(crate) fn go_ready(s: &StudioApp) -> bool {
    s.demo_mode
        || !matches!(
            s.connection,
            comfy_core::types::ConnectionState::Disconnected
                | comfy_core::types::ConnectionState::Denied
        )
}

fn go_button(s: &StudioApp, t: &StudioTheme) -> El {
    let offline = !go_ready(s);
    let reason = if offline {
        Some("Not connected")
    } else {
        s.run_disabled()
    };
    let enabled = reason.is_none();
    let cta = s.action.cta();
    let labelled =
        s.action != ActionKind::Create && (s.composer_width == 0. || s.composer_width >= 520.);
    let mut btn =
        row()
            .key("generate-button")
            .role("button")
            .label(cta)
            .help(reason.map(str::to_owned).unwrap_or_else(|| {
                format!("{cta}  {}", crate::shortcuts::format_chord("mod+enter"))
            }))
            .h(40.)
            .min_w(40.)
            .px(if labelled { 14. } else { 0. })
            .gap(6.)
            .center()
            .radius(20.0)
            .fill(if enabled {
                t.p.accent
            } else {
                t.p.ink.alpha(0.12)
            })
            .hover(if enabled {
                t.p.accent_hover
            } else {
                t.p.ink.alpha(0.12)
            })
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .width_leads();
    if labelled {
        btn = btn.child(text(cta).font(Type::LABEL).color(if enabled {
            t.p.on_accent
        } else {
            t.p.faint
        }))
    }
    btn =
        btn.child(icon(&icons::SEND, 17.0).color(if enabled { t.p.on_accent } else { t.p.faint }));
    if enabled {
        btn.cursor(Cursor::Pointer)
            .shadow(6.0, 18.0, t.p.accent.alpha(0.38))
            .press_scale(0.9)
            .on_press(|s: &mut StudioApp| s.generate(scene_clock().now))
    } else {
        btn.cursor(Cursor::NotAllowed).disabled(true)
    }
}

pub(crate) fn toggle_chip(s: &mut StudioApp, id: &str) {
    toggle_chip_at(s, id, None);
}

/// Toggle a chip popover opened from a panel row, anchored to that row's key.
pub(crate) fn toggle_chip_at(s: &mut StudioApp, id: &str, anchor: Option<&str>) {
    s.open_select = None;
    s.all_model_files = false;
    if s.open_chip.as_deref() == Some(id) {
        s.open_chip = None;
        s.chip_anchor = None;
        s.chip_focus = false;
    } else {
        s.open_chip = Some(id.to_string());
        s.chip_anchor = anchor.map(str::to_string);
        s.chip_focus = true;
        s.chip_search.replace_text("");
        s.lora_add_open = false;
        // The seed field shows the active workflow's seed, never a value left over from
        // another workflow.
        let seed = s
            .active_workflow()
            .map(|w| s.controls(w))
            .unwrap_or_default()
            .iter()
            .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"))
            .and_then(|c| c.value.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_default();
        s.chip_number_edit.replace_text(&seed);
    }
}

/// The option keyboard focus lands on when a picker opens: the selected
/// one when it is showing, else the first eligible one. Blocked starters
/// render as plain text, never as options, so they cannot take focus.
/// Popovers that are not pickers have no target.
pub(crate) fn chip_focus_key(s: &StudioApp) -> Option<String> {
    match s.open_chip.as_deref()? {
        "asset" => Some("browse-assets".into()),
        "workflow" => {
            let choices = s.choices(s.action, s.source.as_deref());
            choices
                .iter()
                .find(|w| w.id == s.active_workflow_id)
                .or_else(|| choices.first())
                .map(|w| format!("preset-{}", w.id))
        }
        "model-only" | "model" => {
            let wf = s.active_workflow()?;
            let mc = s
                .controls(wf)
                .iter()
                .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))?
                .clone();
            let family = if s.all_model_files {
                comfy_core::capabilities::ModelFamily::Unknown
            } else {
                s.capabilities(wf).family
            };
            let query = s.chip_search.text.trim().to_ascii_lowercase();
            let names = s.model_choices(wf, &mc, family);
            let visible: Vec<&String> = names
                .iter()
                .filter(|n| query.is_empty() || n.to_ascii_lowercase().contains(&query))
                .collect();
            let current = mc.value.as_str().unwrap_or("");
            visible
                .iter()
                .find(|n| n.as_str() == current)
                .or_else(|| visible.first())
                .map(|n| format!("model-file-{n}"))
        }
        // Advanced opened from the docked Preset row lands on the choice in force, else
        // the first. While Generate forever blocks the choices nothing takes focus.
        "settings" if s.chip_anchor.as_deref() == Some("chip-preset") => {
            if s.preset_change_blocker().is_some() {
                return None;
            }
            let choices = s.preset_choices();
            choices
                .iter()
                .find(|c| c.selected)
                .or_else(|| choices.first())
                .map(|c| format!("preset-choice-{}", c.id))
        }
        _ => None,
    }
}

/// A hairline between settings popover sections.
fn section_divider(t: &StudioTheme) -> El {
    el().w_full().h(1.0).fill(t.p.line)
}

/// A quiet sentence-case Inter label over a settings popover section.
fn popover_label(t: &StudioTheme, label: &str) -> El {
    text(label.to_string()).font(Type::SECTION).color(t.p.faint)
}

/// A switch row in the settings popover: label on the left, switch on the right.
fn switch_row(
    t: &StudioTheme,
    key: &str,
    label: &str,
    on: bool,
    on_toggle: impl Fn(&mut StudioApp) + 'static,
) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.ink))
        .child(spacer())
        .child(labeled_switch(t, on, label, on_toggle))
}

/// The value a steps or CFG stepper writes, snapped the way the control expects.
/// Snaps to the control's step counted from its minimum, clamps to its range, and writes an
/// integer when the step and minimum are whole numbers.
fn snap_step(v: f64, step: f64, min: f64, max: f64) -> Value {
    let snapped = (min + ((v - min) / step).round() * step).clamp(min, max);
    if step.fract() == 0.0 && min.fract() == 0.0 {
        json!(snapped.round() as i64)
    } else {
        json!((snapped * 1000.0).round() / 1000.0)
    }
}

/// A slider-plus-number editor for a bounded number control in the settings popover: label
/// and value on one line with steppers, a pressable tick bar below.
fn settings_number(s: &StudioApp, t: &StudioTheme, key: &str, ctrl: &Control) -> El {
    let val = ctrl.value.as_f64().unwrap_or(0.0);
    let step = ctrl.step.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(
        if val.fract() == 0.0 && ctrl.key != "cfg" && ctrl.key != "denoise" {
            1.0
        } else {
            0.5
        },
    );
    let raw_min = ctrl.min.unwrap_or(0.0);
    let raw_max = ctrl
        .max
        .unwrap_or(if ctrl.key == "cfg" { 20.0 } else { 100.0 });
    let (min, max) = if raw_min.is_finite() && raw_max.is_finite() && raw_min < raw_max {
        (raw_min, raw_max)
    } else if raw_min.is_finite() && raw_max.is_finite() && raw_max < raw_min {
        (raw_max, raw_min)
    } else {
        (0.0, if ctrl.key == "cfg" { 20.0 } else { 100.0 })
    };
    let nid = ctrl.node_id.clone();
    let kn = ctrl.key.clone();

    let n = nid.clone();
    let key_name = kn.clone();
    let ticks = ui::slider(
        &ctrl.label,
        val,
        min,
        max,
        step,
        t,
        move |s: &mut StudioApp, v| {
            s.update_control_value(&n, &key_name, snap_step(v, step, min, max))
        },
    );
    let nid_dec = nid.clone();
    let kn_dec = kn.clone();
    let nid_inc = nid;
    let kn_inc = kn;

    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink))
                .child(spacer())
                .child(ui::stepper(
                    crate::controls::number_field(
                        s,
                        t,
                        key,
                        &ctrl.node_id,
                        &ctrl.key,
                        val,
                        Some(min),
                        Some(max),
                        ctrl.value.is_i64() || ctrl.value.is_u64(),
                        44.,
                    ),
                    t,
                    move |s: &mut StudioApp| {
                        let next = (val - step).max(min);
                        s.update_control_value(&nid_dec, &kn_dec, snap_step(next, step, min, max));
                    },
                    move |s| {
                        let next = (val + step).min(max);
                        s.update_control_value(&nid_inc, &kn_inc, snap_step(next, step, min, max));
                    },
                )),
        )
        .child(ticks)
}

/// The LoRA list inside the settings popover: each LoRA with its switch, strength and
/// remove, then the search box for adding one.
pub(crate) fn settings_loras(s: &StudioApp, t: &StudioTheme) -> El {
    let mut items = col().w_full().gap(8.0);

    if let Some(wf) = s.active_workflow() {
        let lora_nodes = s.workflow_loras(wf);

        if lora_nodes.is_empty() {
            items = items.child(
                text("No LoRAs in this workflow.")
                    .font(Type::SMALL)
                    .color(t.p.faint),
            );
        }

        // One row per LoRA: its switch, name and known trigger, the strength the run
        // really uses, and remove.
        for (nid, lora_name, strength, enabled) in lora_nodes {
            let nid_toggle = nid.clone();
            let nid_dec = nid.clone();
            let nid_inc = nid.clone();
            let nid_rm = nid.clone();
            let short = lora_label(&lora_name);
            let trigger = comfy_core::prompt_head::lora_trigger(&lora_name);
            let mut names = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(short.clone())
                        .font(Type::LABEL)
                        .color(if enabled { t.p.ink } else { t.p.faint })
                        .truncate(),
                );
            if let Some(trigger) = trigger {
                names = names.child(
                    text(format!("Trigger {trigger}"))
                        .font(Type::SMALL)
                        .color(t.p.muted)
                        .truncate(),
                );
            }
            items = items.child(
                row()
                    .key(format!("lora-row-{nid}"))
                    .w_full()
                    .min_h(44.0)
                    .px(8.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(StudioTheme::R_SM)
                    .fill(t.p.canvas)
                    .child(labeled_switch(t, enabled, &short, move |s| {
                        s.toggle_lora(&nid_toggle);
                    }))
                    .child(names)
                    .child(step_button(t, "\u{2212}", move |s| {
                        let next = ((strength - 0.05) * 100.0).round() / 100.0;
                        s.update_control_value(&nid_dec, "strength_model", json!(next));
                    }))
                    .child(
                        text(format!("{strength:.2}"))
                            .font(Type::NUM)
                            .color(if enabled { t.p.ink } else { t.p.faint })
                            .help("Strength the next run uses".to_string()),
                    )
                    .child(step_button(t, "+", move |s| {
                        let next = ((strength + 0.05) * 100.0).round() / 100.0;
                        s.update_control_value(&nid_inc, "strength_model", json!(next));
                    }))
                    .child(
                        el().role("button")
                            .label(format!("Remove {short}"))
                            .cursor(Cursor::Pointer)
                            .size(24.0, 24.0)
                            .radius(8.0)
                            .center()
                            .hover(t.p.ink.alpha(0.06))
                            .on_press(move |s: &mut StudioApp| {
                                s.remove_lora_from_active(&nid_rm);
                            })
                            .child(icon(&icons::TRASH, 12.0).color(t.p.muted)),
                    ),
            );
        }
    }

    let available = lora_choices(&s.definitions);
    let add_section = if s.lora_add_open {
        lora_add_list(s, t)
    } else if !available.is_empty() {
        row()
            .role("button")
            .label("Add LoRA")
            .cursor(Cursor::Pointer)
            .w_full()
            .h(30.0)
            .radius(10.0)
            .fill(t.p.canvas)
            .hover(t.p.ink.alpha(0.06))
            .center()
            .gap(6.0)
            .on_press(|s: &mut StudioApp| {
                s.lora_add_open = true;
                s.chip_search.replace_text("");
            })
            .child(icon(&icons::PLUS, 12.0).color(t.p.ink))
            .child(text("Add LoRA").font(Type::SMALL).color(t.p.ink))
    } else {
        el()
    };

    col().w_full().gap(8.0).child(items).child(add_section)
}

/// The LoRA search and pick list behind an Add LoRA action. The settings popover
/// and the docked Create panel open the same list with `lora_add_open`.
pub(crate) fn lora_add_list(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let available = lora_choices(&s.definitions);
    let q = s.chip_search.text.trim().to_ascii_lowercase();
    let search = TextInput::new(&s.chip_search)
        .placeholder("Search LoRAs\u{2026}")
        .width(None)
        .on_edit(|s: &mut StudioApp| &mut s.chip_search)
        .on_key(field_escape)
        .build(k);
    let mut pick_list = col().w_full().gap(3.0);
    for name in available
        .iter()
        .filter(|n| q.is_empty() || n.to_ascii_lowercase().contains(&q))
        .take(12)
    {
        let chosen = name.clone();
        pick_list = pick_list.child(
            row()
                .role("button")
                .label(chosen.clone())
                .cursor(Cursor::Pointer)
                .w_full()
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .fill(t.p.canvas)
                .on_press(move |s: &mut StudioApp| {
                    s.add_lora_to_active(&chosen);
                    s.lora_add_open = false;
                })
                .child(
                    text(shorten_model_name(name))
                        .font(Type::SMALL)
                        .color(t.p.ink),
                ),
        );
    }
    col().w_full().gap(6.0).child(search).child(
        col()
            .w_full()
            .max_h(140.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(pick_list),
    )
}

/// One pinned control row inside the settings popover, carrying its old `chip-pin-*` key.
fn settings_pinned(s: &StudioApp, t: &StudioTheme, ctrl: &Control, layer: &mut Vec<El>) -> El {
    let key = format!("chip-pin-{}", ctrl.id);
    let nid = ctrl.node_id.clone();
    let kn = ctrl.key.clone();

    let widget = match ctrl.kind {
        ControlKind::Boolean => {
            let flag = ctrl.value.as_bool().unwrap_or(false);
            let n = nid.clone();
            let kname = kn.clone();
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink))
                .child(spacer())
                .child(labeled_switch(t, flag, &ctrl.label, move |s| {
                    s.update_control_value(&n, &kname, json!(!flag));
                }))
        }
        ControlKind::Number => settings_number(s, t, &key, ctrl),
        ControlKind::Select => col()
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink))
            .child(settings_select(s, t, ctrl, layer)),
        _ => row()
            .w_full()
            .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink)),
    };

    col().key(key).w_full().child(widget)
}

/// A compact field select inside the settings popover. Its menu goes to `layer`, which the
/// popover mounts after its card so the menu draws above it.
fn settings_select(s: &StudioApp, t: &StudioTheme, ctrl: &Control, layer: &mut Vec<El>) -> El {
    let opts: Vec<String> = ctrl
        .options
        .iter()
        .map(|v| {
            v.as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| v.to_string())
        })
        .collect();
    let current = ctrl.options.iter().position(|v| v == &ctrl.value);
    let options = ctrl.options.clone();
    let labels = opts.clone();
    let select_key = format!("chip-sel-{}", ctrl.id);
    let (nid, key_name) = (ctrl.node_id.clone(), ctrl.key.clone());
    let (sk_open, sk_choose) = (select_key.clone(), select_key.clone());
    rune_kit::Select::new(&select_key, &opts)
        .label(&ctrl.label)
        .appearance(rune_kit::SelectAppearance::Field)
        .width(150.0)
        .current(
            current
                .map(|i| opts[i].as_str())
                .or_else(|| ctrl.value.as_str()),
        )
        .open(s.open_select.as_deref() == Some(select_key.as_str()))
        .on_toggle(move |s: &mut StudioApp| {
            if s.open_select.as_deref() == Some(sk_open.as_str()) {
                s.open_select = None;
            } else {
                s.open_select = Some(sk_open.clone());
            }
        })
        .on_close(|s: &mut StudioApp| s.open_select = None)
        .on_choose(move |s: &mut StudioApp, chosen: &str, _| {
            if let Some(i) = labels.iter().position(|label| label == chosen) {
                s.update_control_value(&nid, &key_name, options[i].clone());
            }
            if s.open_select.as_deref() == Some(sk_choose.as_str()) {
                s.open_select = None;
            }
        })
        .build(&t.kit, layer)
}

/// The sampler nodes of a multi-pass graph in run order: a pass that samples the latent of
/// another comes after it. Only nodes with a steps control count, so a graph with one
/// sampler returns one entry and keeps the plain Sampling section.
pub(crate) fn sampling_passes(prompt: &comfy_core::types::Prompt, controls: &[Control]) -> Vec<String> {
    use std::collections::{BTreeSet, VecDeque};
    let mut samplers: Vec<String> = Vec::new();
    for c in controls.iter().filter(|c| c.key == "steps") {
        let is_sampler = prompt
            .get(&c.node_id)
            .is_some_and(|n| n.class_type.to_ascii_lowercase().contains("sampler"));
        if is_sampler && !samplers.contains(&c.node_id) {
            samplers.push(c.node_id.clone());
        }
    }
    if samplers.len() < 2 {
        return samplers;
    }
    // How many other samplers run upstream of each one.
    let upstream = |from: &str| -> usize {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::from([from.to_string()]);
        while let Some(id) = queue.pop_front() {
            let Some(node) = prompt.get(&id) else { continue };
            for v in node.inputs.values() {
                if let Some((src, _)) = comfy_core::workflows::as_link(v, prompt)
                    && seen.insert(src.clone())
                {
                    queue.push_back(src);
                }
            }
        }
        samplers.iter().filter(|s| s.as_str() != from && seen.contains(*s)).count()
    };
    let mut ranked: Vec<(usize, String)> =
        samplers.iter().map(|id| (upstream(id), id.clone())).collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            let num = |s: &str| s.parse::<u64>().unwrap_or(u64::MAX);
            num(&a.1).cmp(&num(&b.1)).then_with(|| a.1.cmp(&b.1))
        })
    });
    ranked.into_iter().map(|(_, id)| id).collect()
}

/// The name of pass `i` in a multi-pass Sampling section.
pub(crate) fn pass_name(i: usize) -> String {
    match i {
        0 => "First pass".into(),
        1 => "Second pass".into(),
        2 => "Third pass".into(),
        n => format!("Pass {}", n + 1),
    }
}

/// One pass of a multi-pass Sampling section: its name, then steps, CFG, sampler and
/// scheduler and, past the first pass, denoise. The first pass keeps the plain
/// `chip-steps` and `chip-cfg` keys.
fn pass_block(
    s: &StudioApp,
    t: &StudioTheme,
    i: usize,
    node: &str,
    controls: &[Control],
    menus: &mut Vec<El>,
) -> El {
    let get = |key: &str| controls.iter().find(|c| c.node_id == node && c.key == key);
    let suffix = if i == 0 { String::new() } else { format!("-{node}") };
    let mut block = col()
        .key(format!("settings-pass-{node}"))
        .role("group")
        .label(pass_name(i))
        .w_full()
        .gap(8.0)
        .pt(if i == 0 { 0.0 } else { 8.0 })
        .child(text(pass_name(i)).font(Type::LABEL).color(t.p.muted));
    if let Some(c) = get("steps") {
        block = block.child(settings_number(s, t, &format!("chip-steps{suffix}"), c));
    }
    if let Some(c) = get("cfg") {
        block = block.child(settings_number(s, t, &format!("chip-cfg{suffix}"), c));
    }
    let mut pair = row().key(format!("settings-sampler-row{suffix}")).w_full().gap(8.0);
    let mut any = false;
    for c in [get("sampler_name"), get("scheduler")].into_iter().flatten() {
        any = true;
        pair = pair.child(el().grow(1.0).min_w(0.0).child(settings_pinned(s, t, c, menus)));
    }
    if any {
        block = block.child(pair);
    }
    if i > 0
        && let Some(c) = get("denoise")
    {
        block = block.child(settings_number(s, t, &format!("chip-denoise{suffix}"), c));
    }
    block
}

/// The matched preset choices for the active draft, or `None` when its graph matches no
/// known lead. Each choice names the pass or LoRA it sets and the value now in force; the
/// one already in force is checked. A tap edits the draft only, so Reset and Restore see it.
pub(crate) fn preset_section(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    let choices = s.preset_choices();
    if choices.is_empty() {
        return None;
    }
    // Generate forever reads the draft for every new run, so the choices wait until
    // it is off. Its switch stays live further down this popover.
    let blocked = s.preset_change_blocker();
    let mut list = col()
        .key("preset-choices")
        .role("group")
        .label("Matched preset")
        .w_full()
        .gap(2.0);
    for choice in choices {
        let id = choice.id.clone();
        let on = choice.selected;
        let mut item = row()
            .key(format!("preset-choice-{}", choice.id))
            .role("menuitemradio")
            .label(choice.label.clone())
            .checked(on)
            .w_full()
            .min_h(30.0)
            .px(8.0)
            .py(5.0)
            .gap(8.0)
            .center_y()
            .radius(8.0)
            .fill(if on { t.p.accent_bg } else { Color::TRANSPARENT });
        item = match blocked {
            Some(reason) => item.help(reason).cursor(Cursor::NotAllowed).disabled(true),
            None => item
                .focusable(true)
                .press_on_return()
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .cursor(Cursor::Pointer)
                .hover(if on { t.p.accent_bg } else { t.p.hover })
                .on_press(move |s: &mut StudioApp| {
                    s.apply_preset_choice(&id);
                }),
        };
        let ink = match (on, blocked.is_some()) {
            (true, _) => t.p.accent_text,
            (false, true) => t.p.faint,
            (false, false) => t.p.ink,
        };
        list = list.child(
            item.child(
                    el().size(14.0, 14.0).center().child(if on {
                        icon(&icons::CHECK, 13.0).color(t.p.accent_text)
                    } else {
                        el()
                    }),
                )
                .child(
                    text(choice.label)
                        .font(Type::SMALL)
                        .color(ink)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    let mut section = col()
        .key("settings-presets")
        .w_full()
        .gap(6.0)
        .child(popover_label(t, "Matched preset"));
    if let Some(reason) = blocked {
        section = section.child(
            text(reason)
                .key("preset-blocked")
                .font(Type::SMALL)
                .color(t.p.muted)
                .wrap(),
        );
    }
    Some(section.child(list))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_chip_popover(
    s: &StudioApp,
    t: &StudioTheme,
    open_id: &str,
    model_ctrl: Option<&Control>,
    width_ctrl: Option<&Control>,
    height_ctrl: Option<&Control>,
    steps_ctrl: Option<&Control>,
    cfg_ctrl: Option<&Control>,
    seed_ctrl: Option<&Control>,
    all_controls: &[Control],
    wf: Option<&comfy_core::types::Workflow>,
    docked: bool,
    popups: &mut Vec<El>,
) {
    let k = &t.kit;
    let mut anchor_key = s
        .chip_anchor
        .clone()
        .unwrap_or_else(|| format!("chip-{open_id}"));
    // Select menus opened from inside the popover; mounted after the card.
    let mut menus: Vec<El> = Vec::new();
    let mut body: Option<El> = None;

    match open_id {
        "asset" if s.sheet_active() => {
            body = crate::sheet_view::asset_menu(s, t, &anchor_key);
        }
        "strength" | "length" | "scale" => {
            if let Some(w) = wf {
                let slots =
                    comfy_core::capabilities::action_controls(s.action, &w.prompt, all_controls);
                let ctrl = match open_id {
                    "strength" => slots.strength,
                    "length" => slots.frames,
                    _ => slots.scale,
                };
                if let Some(c) = ctrl {
                    let mut content = col().w(280.).gap(8.);
                    let presets: Vec<(&str, f64)> = match open_id {
                        "strength" => vec![("Subtle", 0.35), ("Balanced", 0.55), ("Strong", 0.75)],
                        "length" => [("3 s", 3.), ("5 s", 5.)]
                            .map(|(k, n)| {
                                (
                                    k,
                                    (n * slots.fps.and_then(|f| f.value.as_f64()).unwrap_or(24.))
                                        .round(),
                                )
                            })
                            .to_vec(),
                        _ => vec![],
                    };
                    let mut choices = row().gap(4.);
                    for (name, value) in presets {
                        let ctrl = c.clone();
                        choices = choices.child(ui::button(
                            name,
                            ui::ButtonVariant::Secondary,
                            ui::ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                s.update_control_value(
                                    &ctrl.node_id,
                                    &ctrl.key,
                                    snap_step(
                                        value,
                                        ctrl.step.unwrap_or(0.05),
                                        ctrl.min.unwrap_or(0.),
                                        ctrl.max.unwrap_or(1024.),
                                    ),
                                )
                            },
                        ))
                    }
                    content =
                        content
                            .child(choices)
                            .child(settings_number(s, t, "action-value", c));
                    body = Some(content)
                }
            }
        }
        "model" | "model-only" => {
            body = Some(model_picker(s, t, model_ctrl, wf, PickerSection::Model))
        }
        "workflow" | "quick-more" => {
            if s.chip_anchor.is_none() {
                anchor_key = "chip-workflow".to_string();
            }
            body = Some(crate::workflow_chooser::body(s, t))
        }
        "changes" => body = Some(crate::run_summary_ui::changes_body(s, t)),
        "lora" => {
            body = Some(
                col()
                    .key("lora-popover")
                    .w(320.0)
                    .gap(8.0)
                    .child(popover_label(t, "LoRAs for the next run"))
                    .child(
                        col()
                            .w_full()
                            .max_h(360.0)
                            .min_h(0.0)
                            .scroll(ScrollSpec { stick_bottom: false })
                            .child(settings_loras(s, t)),
                    ),
            )
        }
        "size" => {
            let cur_w = width_ctrl.and_then(|c| c.value.as_i64()).unwrap_or(1024);
            let cur_h = height_ctrl.and_then(|c| c.value.as_i64()).unwrap_or(1024);
            let glyphs = [(18.0, 18.0), (15.0, 20.0), (20.0, 15.0), (24.0, 14.0), (14.0, 24.0)];
            let presets: Vec<(&str, i64, i64, f32, f32)> = size_presets(cur_w, cur_h, s.active_family())
                .into_iter()
                .zip(glyphs)
                .map(|((lbl, pw, ph), (rw, rh))| (lbl, pw, ph, rw, rh))
                .collect();
            let mut tiles = row().w_full().gap(6.0);
            let width_target = width_ctrl.map(|c| (c.node_id.clone(), c.key.clone()));
            let height_target = height_ctrl.map(|c| (c.node_id.clone(), c.key.clone()));
            for (lbl, pw, ph, rw, rh) in presets {
                let active = cur_w == pw && cur_h == ph;
                let wt = width_target.clone();
                let ht = height_target.clone();
                tiles = tiles.child(
                    col()
                        .role("button")
                        .label(format!("Aspect {lbl}"))
                        .cursor(Cursor::Pointer)
                        .grow(1.0)
                        .py(8.0)
                        .gap(6.0)
                        .center()
                        .radius(StudioTheme::R_SM)
                        .fill(if active { t.p.accent_bg } else { t.p.canvas })
                        .on_press(move |s: &mut StudioApp| {
                            if let Some((ref nid, ref key)) = wt {
                                s.update_control_value(nid, key, json!(pw));
                            }
                            if let Some((ref nid, ref key)) = ht {
                                s.update_control_value(nid, key, json!(ph));
                            }
                        })
                        .child(
                            el().size(rw, rh)
                                .radius(1.0)
                                .border(1.0, if active { t.p.accent_text } else { t.p.ink })
                                .fill(if active {
                                    t.p.accent_text.alpha(0.25)
                                } else {
                                    t.p.line
                                }),
                        )
                        .child(text(lbl).font(Type::SMALL).color(if active {
                            t.p.accent_text
                        } else {
                            t.p.ink
                        })),
                );
            }

            let mut dims_col = col().w_full().gap(8.0);
            if let Some(wc) = width_ctrl {
                dims_col = dims_col.child(settings_number(s, t, "size-w", wc));
            }
            if let Some(hc) = height_ctrl {
                dims_col = dims_col.child(settings_number(s, t, "size-h", hc));
            }

            body = Some(
                col()
                    .w(290.0)
                    .gap(10.0)
                    .child(popover_label(t, "Aspect and size"))
                    .child(tiles)
                    .child(dims_col),
            );
        }
        "settings" => {
            if s.chip_anchor.is_none() {
                anchor_key = "chip-settings".to_string();
            }
            let mut sections = col().w_full().gap(12.0);

            // Matched preset choices, only while the popover is open and the draft
            // matches a known lead. Discovery reads the graph and applies nothing.
            if s.action == ActionKind::Create
                && let Some(section) = preset_section(s, t)
            {
                sections = sections.child(section).child(section_divider(t));
            }

            // A graph with several sampling passes (a hires fix) gets one block per
            // pass, so a steps or sampler field always says which pass it sets.
            let passes = match wf {
                Some(w) if s.action == ActionKind::Create => {
                    sampling_passes(&w.prompt, all_controls)
                }
                _ => Vec::new(),
            };

            // Steps and CFG.
            let mut sc = col()
                .w_full()
                .gap(8.0)
                .child(popover_label(t, "Sampling"));
            if passes.len() < 2
                && let Some(steps) = steps_ctrl
            {
                sc = sc.child(settings_number(s, t, "chip-steps", steps));
            }
            let slots = wf.map(|w| {
                comfy_core::capabilities::action_controls(s.action, &w.prompt, all_controls)
            });
            if passes.len() < 2
                && let Some(cfg) = if s.action == ActionKind::Edit {
                    slots.as_ref().and_then(|s| s.guidance).or(cfg_ctrl)
                } else {
                    cfg_ctrl.or_else(|| slots.as_ref().and_then(|s| s.guidance))
                }
            {
                sc = sc.child(settings_number(s, t, "chip-cfg", cfg));
            }
            if passes.len() >= 2 {
                for (i, node) in passes.iter().enumerate() {
                    sc = sc.child(pass_block(s, t, i, node, all_controls, &mut menus));
                }
            }
            if let Some(slots) = slots {
                if s.action == ActionKind::Create && passes.len() < 2 {
                    // Sampler and Scheduler side by side, as compact selects like the Tune
                    // drawer's.
                    let mut pair = row().key("settings-sampler-row").w_full().gap(8.0);
                    let mut any = false;
                    for c in [slots.sampler_name, slots.scheduler].into_iter().flatten() {
                        any = true;
                        pair = pair.child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .child(settings_pinned(s, t, c, &mut menus)),
                        )
                    }
                    if any {
                        sc = sc.child(pair)
                    }
                }
                if s.action == ActionKind::Animate {
                    if let Some(c) = slots.fps {
                        sc = sc.child(settings_number(s, t, "animate-fps", c))
                    }
                    if let Some(c) = slots.shift {
                        sc = sc.child(settings_number(s, t, "animate-shift", c))
                    }
                    if let Some((w, h)) = slots.width.zip(slots.height) {
                        let mut line = row()
                            .gap(4.)
                            .child(text("Resolution").font(Type::SMALL).color(t.p.muted));
                        for (label, area) in [("480p", 399360), ("720p", 901120)] {
                            let (wid, hid) = (w.node_id.clone(), h.node_id.clone());
                            line = line.child(ui::button(
                                label,
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Sm,
                                false,
                                t,
                                move |s: &mut StudioApp| {
                                    if let Some(d) = s
                                        .results
                                        .iter()
                                        .find(|r| Some(&r.id) == s.source.as_ref())
                                        .and_then(|r| r.dimensions)
                                    {
                                        let (w, h) = comfy_core::capabilities::fit_dims(
                                            d.width, d.height, area, 32,
                                        );
                                        s.update_control_value(&wid, "width", w.into());
                                        s.update_control_value(&hid, "height", h.into());
                                    }
                                },
                            ))
                        }
                        sc = sc.child(line)
                    }
                }
                if s.action == ActionKind::Upscale {
                    if let Some(c) = slots.upscale_model {
                        sc = sc.child(settings_pinned(s, t, c, &mut menus))
                    }
                    if slots.steps.is_some()
                        && let Some(c) = slots.strength
                    {
                        sc = sc.child(settings_number(s, t, "upscale-strength", c))
                    }
                }
            }
            sections = sections.child(sc).child(section_divider(t));

            // Seed.
            let seed_idx = match s.seed_mode {
                SeedMode::Random => 0,
                SeedMode::Fixed => 1,
                SeedMode::Increment => 2,
            };
            let mut seed_section = col()
                .key("chip-seed")
                .w_full()
                .gap(8.0)
                .child(popover_label(t, "Seed"))
                .child(
                    ui::segmented(
                        &["Random", "Fixed", "Increment"],
                        seed_idx,
                        t,
                        |s: &mut StudioApp, idx| {
                            s.seed_mode = match idx {
                                0 => SeedMode::Random,
                                1 => SeedMode::Fixed,
                                _ => SeedMode::Increment,
                            };
                        },
                    )
                    .label("Seed mode"),
                );
            if let Some(sc) = seed_ctrl {
                let nid = sc.node_id.clone();
                let key_name = sc.key.clone();
                let nid_apply = nid.clone();
                let key_apply = key_name.clone();
                let field = TextInput::new(&s.chip_number_edit)
                    .placeholder("Seed")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.chip_number_edit)
                    .on_key(field_escape)
                    .on_submit(move |s: &mut StudioApp, _| {
                        if let Ok(n) = s.chip_number_edit.text.trim().parse::<u64>() {
                            s.update_control_value(&nid_apply, &key_apply, json!(n));
                        }
                    })
                    .build(k);
                let nid_rnd = nid.clone();
                let key_rnd = key_name.clone();
                seed_section = seed_section.child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(field.grow(1.0))
                        .child(step_button(t, "Rnd", move |s| {
                            let r = (scene_clock().now * 1_000_000.0) as i64 & 0x7fff_ffff;
                            s.chip_number_edit.replace_text(&r.to_string());
                            s.update_control_value(&nid_rnd, &key_rnd, json!(r));
                        })),
                );
            }
            if seed_ctrl.is_some() && s.action != ActionKind::Upscale {
                sections = sections.child(seed_section).child(section_divider(t))
            }

            // LoRAs.
            sections = sections
                .child(
                    col()
                        .key("chip-loras")
                        .w_full()
                        .gap(8.0)
                        .child(popover_label(t, "LoRAs"))
                        .child(settings_loras(s, t)),
                )
                .child(section_divider(t));

            // Pinned controls, if any.
            if let Some(w) = wf {
                let pinned: Vec<&Control> = all_controls
                    .iter()
                    .filter(|c| {
                        w.pinned.contains(&c.id)
                            && c.kind != ControlKind::Image
                            && !matches!(
                                c.key.as_str(),
                                "ckpt_name"
                                    | "unet_name"
                                    | "model_name"
                                    | "width"
                                    | "height"
                                    | "steps"
                                    | "cfg"
                                    | "sampler_name"
                                    | "scheduler"
                                    | "seed"
                                    | "noise_seed"
                            )
                    })
                    .collect();
                if !pinned.is_empty() {
                    let mut pin_col = col()
                        .w_full()
                        .gap(8.0)
                        .child(popover_label(t, "Pinned controls"));
                    for ctrl in pinned {
                        pin_col = pin_col.child(settings_pinned(s, t, ctrl, &mut menus));
                    }
                    sections = sections.child(pin_col).child(section_divider(t));
                }
            }

            // Quality: what the next run uses, Fast or Full.
            if steps_ctrl.is_some() {
                let q = s.effective_run_summary().quality;
                sections = sections.child(
                    row()
                        .key("settings-quality")
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(text("Quality").font(Type::SMALL).color(t.p.ink))
                        .child(spacer())
                        .child(
                            ui::segmented(
                                &["Fast", "Full"],
                                if q == comfy_core::models::Quality::Draft { 0 } else { 1 },
                                t,
                                |s: &mut StudioApp, idx| {
                                    s.set_quality(if idx == 0 {
                                        comfy_core::models::Quality::Draft
                                    } else {
                                        comfy_core::models::Quality::Final
                                    })
                                },
                            )
                            .label("Quality"),
                        ),
                );
            }
            // Images per run.
            if matches!(s.action, ActionKind::Create | ActionKind::Vary | ActionKind::Edit) {
                let idx = match s.batch_runs {
                    1 => 0,
                    2 => 1,
                    _ => 2,
                };
                sections = sections
                    .child(
                        row()
                            .key("settings-batch")
                            .w_full()
                            .center_y()
                            .gap(8.0)
                            .child(text("Images per run").font(Type::SMALL).color(t.p.ink))
                            .child(spacer())
                            .child(
                                ui::segmented(&["1", "2", "4"], idx, t, |s: &mut StudioApp, idx| {
                                    s.batch_runs = [1, 2, 4][idx.min(2)];
                                    if s.action == ActionKind::Vary {
                                        s.vary_count = s.batch_runs;
                                    }
                                    s.draft_revision = s.draft_revision.wrapping_add(1);
                                })
                                .label("Images per run"),
                            ),
                    )
                    .child(section_divider(t));
            }

            // Prompt toggles, then the footer link to the Tune drawer.
            let avoid_label = if s.negative_changed() { "Avoid (edited)" } else { "Avoid" };
            if has_negative(s) {
                sections = sections.child(switch_row(
                    t,
                    "settings-negative",
                    avoid_label,
                    s.show_negative,
                    |s: &mut StudioApp| s.show_negative = !s.show_negative,
                ));
            }
            sections = sections
                .child(switch_row(
                    t,
                    "auto-queue-toggle",
                    "Generate forever",
                    s.auto_queue,
                    |s: &mut StudioApp| s.set_generate_forever(!s.auto_queue, scene_clock().now),
                ))
                .child(switch_row(
                    t,
                    "rail-follow",
                    "Select new takes as they finish",
                    s.follow_latest,
                    |s: &mut StudioApp| {
                        s.follow_latest = !s.follow_latest;
                        if s.follow_latest
                            && let Some(id) = {
                                let first = s.feed_results().next().map(|r| r.id.clone());
                                first
                            }
                        {
                            s.selected_result_id = Some(id);
                        }
                    },
                ))
                .child(section_divider(t))
                .child(
                    row()
                        .key("settings-all-controls")
                        .role("button")
                        .label("All controls")
                        .cursor(Cursor::Pointer)
                        .w_full()
                        .h(30.0)
                        .px(9.0)
                        .center_y()
                        .gap(6.0)
                        .radius(10.0)
                        .hover(t.p.ink.alpha(0.06))
                        .on_press(|s: &mut StudioApp| {
                            s.open_chip = None;
                            s.tune_drawer_open = true;
                        })
                        .child(text("All controls").font(Type::LABEL).color(t.p.muted))
                        .child(spacer())
                        .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(t.p.faint)),
                )
                .child(interrupt_button(t));

            // The list shrinks with the card when the window is short, so it scrolls to
            // its last row instead of running off the window.
            body = Some(
                col()
                    .key("settings-scroll")
                    .w(340.0)
                    .max_h(440.0)
                    .min_h(0.0)
                    .shrink()
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(sections),
            );
        }
        _ => {}
    }

    if let Some(content) = body {
        popups.push(scrim("chip-popover-scrim", |s: &mut StudioApp| {
            s.open_chip = None;
            s.open_select = None;
        }));
        let mut card = t.floating(
            col()
                .key("chip-popover")
                .role("group")
                // A press on the popover's own padding must not reach the scrim.
                .on_press(|_: &mut StudioApp| {})
                .min_h(0.0)
                .padding(14.0)
                .radius(StudioTheme::R_MD)
                .fill(t.p.raised)
                .child(content),
        );
        // A picker hands focus back to the row that opened it when it
        // closes (Esc, a pick, or the scrim).
        if matches!(open_id, "asset" | "workflow" | "quick-more" | "model-only" | "model" | "changes") {
            card = card.focus_return(anchor_key.clone());
        }
        // Advanced opened from a docked panel row (Seed, Preset, Advanced) sits beside the
        // panel, level with that row. Beside it, the window clamps the card on both
        // ends and fits its height, wherever the row sits or the window is resized;
        // above a low row it could run off the bottom. The floating composer keeps
        // the card above its chip.
        let docked_row = docked
            && open_id == "settings"
            && matches!(
                s.chip_anchor.as_deref(),
                Some("chip-preset" | "chip-seed" | "panel-advanced")
            );
        let (place_on, placement, gap) = if docked_row {
            let side = if s.sheet_active() { Placement::RightStart } else { Placement::LeftStart };
            (format!("{anchor_key}-row"), side, 22.0)
        } else if open_id == "asset" {
            (anchor_key.clone(), Placement::BottomStart, 4.0)
        } else {
            (anchor_key.clone(), Placement::TopStart, 6.0)
        };
        popups.push(popover::anchored(k, card, &place_on, placement, gap));
        popups.extend(menus);
    }
}

/// Which half of the combined picker a panel row opens (brief section 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickerSection {
    Both,
    Workflow,
    Model,
}

/// The family of the model file the workflow loads now, else the workflow's own.
/// The workflow and model picker: what can run in this mode, what could with one more
/// thing installed, then the model files the workflow can load.
fn model_picker(
    s: &StudioApp,
    t: &StudioTheme,
    model_ctrl: Option<&Control>,
    wf: Option<&comfy_core::types::Workflow>,
    section: PickerSection,
) -> El {
    use comfy_core::types::WorkflowSource;
    let k = &t.kit;
    let picker_section = section;
    // The docked panel pickers (Workflow and Model rows) are 340 wide in
    // total, card padding included, so the body is 312. The floating
    // composer's combined picker keeps its wider body.
    let body_w = if section == PickerSection::Both {
        340.0
    } else {
        312.0
    };
    let mut body = col().w(body_w).max_h(560.0).gap(6.0);

    // Workflows that can run now. Built-in ones go by their model, yours by name.
    let choices = s.choices(s.action, s.source.as_deref());
    let wf_query = s.chip_search.text.trim().to_ascii_lowercase();
    let mut list = col().w_full().gap(2.0);
    for w in &choices {
        if section == PickerSection::Workflow
            && !wf_query.is_empty()
            && !s.preset_name(w).to_ascii_lowercase().contains(&wf_query)
        {
            continue;
        }
        let id = w.id.clone();
        let family = s.capabilities(w).family;
        let detail = if w.source == WorkflowSource::Starter {
            "Built in".to_string()
        } else if family == comfy_core::capabilities::ModelFamily::Unknown {
            "Yours".to_string()
        } else {
            format!("Yours, {}", comfy_core::models::profile(family).name)
        };
        list = list.child(
            ui::menu_row(
                &s.preset_name(w),
                &detail,
                id == s.active_workflow_id,
                t,
                move |s: &mut StudioApp| {
                    s.pick_workflow(&id);
                    s.chip_search.text.clear();
                    if section == PickerSection::Workflow {
                        s.open_chip = None;
                        s.chip_anchor = None;
                    }
                },
            )
            .key(format!("preset-{}", w.id))
            .focusable(true)
            .press_on_return(),
        );
    }
    if choices.is_empty() {
        list = list.child(
            text(format!(
                "Nothing on this server can {} yet.",
                s.action.label().to_lowercase()
            ))
            .font(Type::SMALL)
            .color(t.p.muted)
            .py(6.0),
        );
    }
    // Built-in workflows that need something first, dimmed with what they need.
    if !s.action.needs_source() || !choices.is_empty() {
        let blocked = s.blocked_starters(s.action);
        if !blocked.is_empty() {
            list = list.child(popover_label(t, "Needs setup").pt(8.0).px(8.0));
        }
        for (w, why) in blocked.into_iter().take(4) {
            list = list.child(
                col()
                    .key(format!("preset-blocked-{}", w.id))
                    .w_full()
                    .px(8.0)
                    .py(5.0)
                    .gap(1.0)
                    .child(text(s.preset_name(w)).font(Type::LABEL).color(t.p.faint))
                    .child(text(why).font(Type::SMALL).color(t.p.faint).truncate()),
            );
        }
    }
    if section != PickerSection::Model {
        if section == PickerSection::Workflow && choices.len() > 8 {
            body = body.child(
                TextInput::new(&s.chip_search)
                    .placeholder("Search workflows…")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.chip_search)
                    .on_key(field_escape)
                    .build(k),
            );
        }
        // A menu focus group: Up and Down rove among the focusable
        // options (blocked rows are plain text and stay out), Home and
        // End jump to the ends, and opening focuses the selected row.
        body = body.child(popover_label(t, "Workflow")).child(
            col()
                .w_full()
                .min_h(0.0)
                .max_h(240.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .role("menu")
                .focus_group()
                .child(list),
        );
    }

    if section != PickerSection::Workflow
        && let (Some(mc), Some(w)) = (model_ctrl, wf)
    {
        let query = s.chip_search.text.trim().to_ascii_lowercase();
        let current = mc.value.as_str().unwrap_or("");
        let family = if s.all_model_files {
            comfy_core::capabilities::ModelFamily::Unknown
        } else {
            s.capabilities(w).family
        };
        let names = s.model_choices(w, mc, family);
        let mut files = col().w_full().gap(2.0);
        for name in names.iter() {
            if !query.is_empty() && !name.to_ascii_lowercase().contains(&query) {
                continue;
            }
            let is_cur = name == current;
            let chosen = name.to_string();
            let nid = mc.node_id.clone();
            let key = mc.key.clone();
            files = files.child(
                row()
                    .role("menuitemradio")
                    .label(chosen.clone())
                    .checked(is_cur)
                    .key(format!("model-file-{chosen}"))
                    .focusable(true)
                    .press_on_return()
                    .focus_ring(2.0, 2.0, t.p.accent_text)
                    .focus_selected(is_cur)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(30.0)
                    .px(8.0)
                    .gap(6.0)
                    .center_y()
                    .radius(6.0)
                    .fill(if is_cur { t.p.accent_bg } else { Color::TRANSPARENT })
                    .hover(t.p.hover)
                    .on_press(move |s: &mut StudioApp| {
                        s.choose_model(&nid, &key, &chosen);
                        s.open_chip = None;
                    })
                    .child(
                        text(shorten_model_name(name))
                            .font(Type::SMALL)
                            .color(if is_cur { t.p.accent_text } else { t.p.ink })
                            .truncate(),
                    )
                    .child(spacer())
                    .child(if is_cur {
                        icon(&icons::CHECK, 12.0).color(t.p.accent_text)
                    } else {
                        el()
                    }),
            );
        }
        if names.is_empty() {
            files = files.child(
                text("No matching files on the server")
                    .font(Type::SMALL)
                    .color(t.p.muted)
                    .py(4.0),
            );
        }
        let profile = comfy_core::models::profile(family_of_current(s, wf, current));
        let mut section = col().w_full().gap(6.0).pt(6.0).child(
                row()
                    .w_full()
                    .center_y()
                    .child(popover_label(t, "Model file"))
                    .child(spacer())
                    .child(text(profile.name).font(Type::SMALL).color(t.p.faint)),
            );
        if names.len() > 8 {
            section = section.child(
                TextInput::new(&s.chip_search)
                    .placeholder("Filter files\u{2026}")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.chip_search)
                    .on_key(field_escape)
                    .build(k),
            );
        }
        section = section.child(
            col()
                .w_full()
                .min_h(0.0)
                .max_h(200.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .role("menu")
                .focus_group()
                .child(files),
        );
        if !s.all_model_files {
            section = section.child(ui::button(
                "Show every file",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| s.all_model_files = true,
            ));
        }
        let running_model = if picker_section == PickerSection::Model {
            s.queue
                .iter()
                .find(|j| j.running())
                .and_then(|j| {
                    comfy_core::capabilities::prompt_params(&j.prompt)
                        .into_iter()
                        .find(|(k, _)| k == "Model")
                        .map(|(_, v)| v)
                })
        } else {
            None
        };
        // The top hairline separates the model files from what sits above
        // them. In the docked Model-only picker with no run header nothing
        // does, so it would float at the top of the card with nothing over it.
        if picker_section != PickerSection::Model || running_model.is_some() {
            section = section.border_sides([1.0, 0.0, 0.0, 0.0], t.p.line);
        }
        if let Some(name) = running_model {
            body = body.child(
                text(format!("Running uses {name}"))
                    .font(Type::SMALL)
                    .color(t.p.muted),
            );
        }
        body = body.child(section);
    }

    body.child(
        row()
            .w_full()
            .gap(6.0)
            .pt(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
            .child(ui::button(
                "Edit in graph",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| s.open_composer_in_graph(),
            ))
            .child(spacer())
            .child(ui::button(
                "All workflows",
                ui::ButtonVariant::Ghost,
                ui::ButtonSize::Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    s.page = crate::state::Page::Workflows;
                    s.open_chip = None
                },
            )),
    )
}

fn family_of_current(
    s: &StudioApp,
    wf: Option<&comfy_core::types::Workflow>,
    current: &str,
) -> comfy_core::capabilities::ModelFamily {
    let from_file = comfy_core::capabilities::model_family(current);
    if from_file != comfy_core::capabilities::ModelFamily::Unknown {
        return from_file;
    }
    wf.map(|w| s.capabilities(w).family)
        .unwrap_or(comfy_core::capabilities::ModelFamily::Unknown)
}


/// The row of tag pills, shared by the prompt and Avoid. A press on a pill keeps the caret
/// in its field, so the tag lands where the word was.
pub(crate) fn tag_row(s: &StudioApp, t: &StudioTheme, suggestions: &[comfy_core::tags::Suggestion]) -> El {
    let mut strip = row().key("tag-suggestions").h(26.0).gap(6.0).center_y();
    for (idx, sug) in suggestions.iter().enumerate() {
        let active = idx == s.tag_index.min(suggestions.len() - 1);
        let cat = category_name(sug.tag.category);
        let cnt = format_count(sug.tag.count);
        let label = format!("{}, {cnt}", sug.tag.name);
        strip = strip.child(
            row()
                .key(format!("tag-sug-{idx}"))
                .role("button")
                .label(label)
                .cursor(Cursor::Pointer)
                .h(24.0)
                .px(10.0)
                .gap(5.0)
                .center_y()
                .radius(12.0)
                .focusable(false)
                // The highlighted pill is the one Tab or Return takes.
                .fill(if active { t.p.accent_bg } else { t.p.ink.alpha(0.05) })
                .border(1.0, if active { t.p.accent.alpha(0.55) } else { t.p.line })
                .hover(if active { t.p.accent_bg } else { t.p.ink.alpha(0.10) })
                .on_press(move |s: &mut StudioApp| {
                    s.accept_tag_suggestion(idx);
                })
                .child(
                    text(sug.tag.name.clone())
                        .font(Type::SMALL)
                        .color(if active { t.p.accent_text } else { t.p.ink }),
                )
                .child(
                    text(format!("{cat} {cnt}"))
                        .font(Type::SMALL)
                        .color(t.p.faint),
                ),
        );
    }
    row()
        .w_full()
        .h(26.0)
        .scroll_x()
        .preserve_focus_on_press(true)
        .child(strip)
}

/// A workflow's label in the quick switcher. Names like "JANIMA Anima - BunnySlop HiRes"
/// split at " - " into a base and a variant: the variant shows when another workflow in
/// the list shares the base, else the base does. Other names show whole. The full name is
/// always the tab's label and help text.
pub(crate) fn quick_label(name: &str, names: &[String]) -> String {
    let Some((base, variant)) = name.split_once(" - ") else {
        return name.to_string();
    };
    let (base, variant) = (base.trim(), variant.trim());
    let shared = names
        .iter()
        .filter(|n| n.split_once(" - ").is_some_and(|(b, _)| b.trim() == base))
        .count()
        > 1;
    if shared && !variant.is_empty() {
        variant.to_string()
    } else if base.is_empty() {
        name.to_string()
    } else {
        base.to_string()
    }
}

/// A LoRA file's name for people: no folder or extension, underscores as spaces.
pub(crate) fn lora_label(file: &str) -> String {
    shorten_model_name(file).replace('_', " ")
}

/// The LoRA chip by the model chip: the active workflow's LoRAs at a glance (one by name
/// and strength, several by how many are on), opening their switches. Hidden when the
/// workflow has none.
pub(crate) fn lora_chip(s: &StudioApp, t: &StudioTheme, narrow: bool) -> Option<El> {
    let wf = s.active_workflow()?;
    let loras = s.workflow_loras(wf);
    if loras.is_empty() {
        return None;
    }
    let open = s.open_chip.as_deref() == Some("lora");
    let on = loras.iter().filter(|l| l.3).count();
    let any_on = on > 0;
    let fg = if open || any_on { t.p.accent_text } else { t.p.faint };
    // The first LoRA that is on, by name and the strength the run uses, and how many
    // more are on; with none on, the first by name as off.
    let enabled: Vec<_> = loras.iter().filter(|l| l.3).collect();
    let (label, detail) = match enabled.as_slice() {
        [] => {
            let short = lora_label(&loras[0].1);
            let help = if loras.len() == 1 {
                format!("{short} is off")
            } else {
                format!("All {} LoRAs are off", loras.len())
            };
            (short, ("Off".to_string(), help))
        }
        [first, rest @ ..] => {
            let short = lora_label(&first.1);
            let value = if rest.is_empty() {
                format!("{:.2}", first.2)
            } else {
                format!("{:.2} +{}", first.2, rest.len())
            };
            let help = enabled
                .iter()
                .map(|l| format!("{} at {:.2}", lora_label(&l.1), l.2))
                .collect::<Vec<_>>()
                .join(", ");
            (short, (value, format!("{help} on")))
        }
    };
    let (value, help) = detail;
    let mut chip = ghost_button(t, "chip-lora", &format!("LoRA {help}"), open, |s: &mut StudioApp| {
        toggle_chip(s, "lora")
    })
    .min_w(0.0)
    .help(format!("{help}. Press to switch LoRAs for the next run"))
    .child(
        el().key("chip-lora-dot")
            .size(6.0, 6.0)
            .radius(3.0)
            .fill(if any_on { t.p.accent_text } else { t.p.line_strong }),
    );
    if !narrow {
        chip = chip.child(text(label).font(Type::LABEL).color(fg).max_w(120.0).truncate());
    }
    chip = chip.child(text(value).font(Type::NUM).color(if any_on { t.p.ink } else { t.p.faint }));
    Some(chip)
}

/// Mod+[ and Mod+] step through the quick switcher's workflows and keep the prompt's
/// subject; with Shift they step the model files. Native Command brackets on macOS arrive
/// as `Key::Command`, Ctrl brackets as text with the Ctrl flag.
pub fn workflow_step_keys(s: &mut StudioApp, ev: &rune::KeyEvent) -> bool {
    if ev.mods.alt {
        return false;
    }
    let bracket = match &ev.key {
        Key::Text(t) if ev.mods.ctrl || ev.mods.cmd => match t.as_str() {
            "[" => Some((false, false)),
            "]" => Some((true, false)),
            "{" => Some((false, true)),
            "}" => Some((true, true)),
            _ => None,
        },
        _ if ev.is_command('[') => Some((false, ev.mods.shift)),
        _ if ev.is_command(']') => Some((true, ev.mods.shift)),
        _ => None,
    };
    let Some((forward, shift)) = bracket else {
        return false;
    };
    let delta = if forward { 1 } else { -1 };
    if shift {
        s.cycle_model_quick(delta);
    } else {
        s.cycle_workflow_quick(delta);
    }
    true
}

/// ⌘↵ generates and ⇧⌘↵ turns Generate forever on or off, from either prompt field.
pub fn run_keys(s: &mut StudioApp, ev: &rune::KeyEvent) -> bool {
    if !(ev.is_command('\r') || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl))) {
        return false;
    }
    if ev.mods.shift {
        s.set_generate_forever(!s.auto_queue, scene_clock().now);
    } else {
        s.generate(scene_clock().now);
    }
    true
}

/// The infinity button beside Generate: on, a new picture starts as each one finishes.
pub(crate) fn forever_button(s: &StudioApp, t: &StudioTheme, enabled: bool, labelled: bool) -> El {
    let on = s.auto_queue;
    let keys = crate::shortcuts::format_chord("mod+shift+enter");
    let help = if on {
        format!("Generate forever is on. Press to stop after this picture  {keys}")
    } else {
        format!("Generate forever: start a new picture as each one finishes  {keys}")
    };
    let mut b = row()
        .key("generate-forever")
        .role("switch")
        .label("Generate forever")
        .checked(on)
        .help(help)
        .size(40., 40.)
        .center()
        .radius(20.)
        .fill(if on { t.p.accent_bg } else { Color::TRANSPARENT })
        .border(1., if on { t.p.accent.alpha(0.55) } else { t.p.line_strong })
        .focus_ring(2., 2., t.p.accent_text)
        .child(icon(&icons::INFINITY, 18.).color(if on {
            t.p.accent_text
        } else if enabled {
            t.p.muted
        } else {
            t.p.faint
        }));
    if labelled {
        b = b.w(104.).h(36.).gap(5.).radius(12.).child(
            text(if on { "End loop" } else { "Continuous" })
                .font(Type::SMALL)
                .color(if on { t.p.accent_text } else { t.p.muted }),
        );
    }
    if enabled || on {
        b = b
            .cursor(Cursor::Pointer)
            .hover(if on { t.p.accent_bg } else { t.p.hover })
            .press_scale(0.92)
            .on_press(|s: &mut StudioApp| s.set_generate_forever(!s.auto_queue, scene_clock().now));
    } else {
        b = b.cursor(Cursor::NotAllowed).disabled(true);
    }
    b
}

/// Benchmark entry point for the typing path (perf_tests B3).
pub fn tags_follow_typing_pub(s: &mut StudioApp) {
    tags_follow_typing(s);
}

/// Typing in either field brings the pills back with the first one highlighted. The
/// text stays in the edits while typing (brief H1): no workflow write, no graph or
/// route-cache invalidation. The draft revision and edit time move instead, for the
/// panel memo and the Auto typing pause.
pub(crate) fn tags_follow_typing(s: &mut StudioApp) {
    s.tag_index = 0;
    s.tags_dismissed = false;
    s.draft_revision = s.draft_revision.wrapping_add(1);
    s.last_draft_edit_at = s.clock;
}

/// The keys tag pills answer while they show: Tab or Return takes the highlighted one, Up
/// and Down move the highlight, Esc puts them away. Left and Right still move the caret.
/// `None` leaves the key to the field.
pub(crate) fn tag_keys(s: &mut StudioApp, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> Option<bool> {
    let plain = !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let sugs = s.current_tag_suggestions();
    if !plain || sugs.is_empty() {
        return None;
    }
    let idx = s.tag_index.min(sugs.len() - 1);
    match ev.key {
        Key::Tab | Key::Enter if !ev.mods.shift => Some(s.accept_tag_suggestion(idx)),
        Key::Up | Key::Down => {
            let n = sugs.len();
            s.tag_index = if ev.key == Key::Down { (idx + 1) % n } else { (idx + n - 1) % n };
            tx.scroll_into_view(format!("tag-sug-{}", s.tag_index));
            Some(true)
        }
        _ => None,
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn presets_keep_the_pixel_count() {
        let sdxl = ModelFamily::Sdxl;
        assert_eq!(size_presets(1024, 1024, sdxl)[3], ("16:9", 1344, 768));
        assert_eq!(size_presets(2048, 2048, sdxl)[0], ("1:1", 2048, 2048));
        assert_eq!(size_presets(2048, 2048, sdxl)[3], ("16:9", 2688, 1536));
        assert_eq!(aspect_label(2048, 2048, sdxl), "1:1");
        for (_, w, h) in size_presets(4096, 4096, sdxl) {
            assert_eq!((w % 32, h % 32), (0, 0));
        }
    }

    #[test]
    fn quick_labels_shorten_long_names_without_losing_them() {
        let names: Vec<String> = [
            "JANIMA Anima - BunnySlop HiRes",
            "JANIMA Anima - Clean HiRes",
            "Anima Aesthetic v1.1 - Beach",
            "One Obsession Anima v5 Turbo - Beach",
            "Krea2 Sick Ollie - Manga Sketch",
            "SDXL",
        ]
        .map(String::from)
        .to_vec();
        let labels: Vec<String> = names.iter().map(|n| quick_label(n, &names)).collect();
        assert_eq!(
            labels,
            ["BunnySlop HiRes", "Clean HiRes", "Anima Aesthetic v1.1", "One Obsession Anima v5 Turbo", "Krea2 Sick Ollie", "SDXL"]
        );
    }

    #[test]
    fn krea2_presets_are_its_native_sizes() {
        let k = ModelFamily::Krea2;
        assert_eq!(aspect_label(1664, 1120, k), "3:2");
        assert_eq!(aspect_label(1120, 1664, k), "2:3");
        assert_eq!(aspect_label(1376, 1376, k), "1:1");
        assert_eq!(size_presets(1664, 1120, k)[2], ("3:2", 1664, 1120));
        // Far from its native area (a hand-set 4 MP size) the presets scale as usual.
        assert_eq!(size_presets(2048, 2048, k)[0], ("1:1", 2048, 2048));
    }
}
