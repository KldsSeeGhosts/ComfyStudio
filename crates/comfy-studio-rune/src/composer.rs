use crate::controls::{format_num, labeled_switch, shorten_model_name, step_button};
use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::tags::{adjust_prompt_weight, category_name, format_count};
use comfy_core::types::ActionKind;
use comfy_core::types::{Control, ControlKind, SeedMode};
use comfy_core::workflows::{is_lora_class, lora_choices};
use rune::{Color, Cursor, El, Key, ScrollSpec, col, el, icon, row, scene_clock, spacer, text};
use rune_kit::{Placement, TextInput, popover, scrim};
use serde_json::{Value, json};

/// The floating composer under the stage: one calm pill holding the prompt, a quiet row of
/// ghost controls and the round Generate button. Returns the pill and, when a popover is
/// open, the overlay to mount in the layer vec.
pub fn build_composer(s: &StudioApp, t: &StudioTheme) -> (El, Option<El>) {
    let k = &t.kit;
    let suggestions = s.current_tag_suggestions();
    let focused = s.prompt_edit.focused || s.negative_edit.focused;
    let mut popups: Vec<El> = Vec::new();

    // One floating surface, `R_LG` corners. The hairline warms to coral only while a prompt
    // field has focus; nothing else signals focus.
    let mut deck = col()
        .key("prompt-composer")
        .w_full()
        .max_w(760.0)
        .min_w(0.0)
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .radius(20.0)
        // Frosted glass: the feed scrolls under the bar blurred, so images stay readable
        // as colour while the prompt stays legible. One blur per frame from here.
        .backdrop_blur(22.0)
        .fill(t.p.floating.alpha(0.8))
        .border(
            1.0,
            if focused {
                t.p.accent_text.alpha(0.6)
            } else {
                t.p.line
            },
        )
        .box_shadow(t.large_shadow())
        .on_layout(|s: &mut StudioApp, r: [f32; 4]| s.composer_width = r[2]);
    let src = s.source.as_ref().and_then(|id| s.take(id));
    let candidate = s.source.as_deref().or(s.selected_result_id.as_deref());
    let mut tabs = row()
        .key("composer-actions")
        .h(if src.is_some() { 48. } else { 28. })
        .center_y()
        .gap(2.);
    if let Some(r) = src {
        let id = r.id.clone();
        tabs = tabs.child(
            crate::compare::media(s, r, t, rune::SurfaceFit::Fill)
                .size(40., 40.)
                .clip_rounded(8.)
                .on_press_tx(move |s: &mut StudioApp, tx| {
                    s.select_result(&id);
                    crate::viewer::open_fullscreen_viewer(s, tx)
                }),
        )
    }
    let available = s.available_actions();
    let eligible = src
        .or_else(|| candidate.and_then(|id| s.take(id)))
        .is_some_and(|r| s.eligible_source(r));
    for a in ActionKind::ALL {
        let disabled = a.needs_source() && (!eligible || !available[a as usize]);
        let (fg, bg) = t.tint(a);
        let active = a == s.action;
        let id = candidate.map(str::to_string);
        let mut tab = row()
            .role("button")
            .label(a.label())
            .h(28.)
            .px(8.)
            .center()
            .gap(4.)
            .radius(8.)
            .fill(if active { bg } else { Color::TRANSPARENT })
            .hover(t.p.hover)
            .focus_ring(2., 2., t.p.accent_text)
            .child(icon(icons::action(a), 14.).color(if active { fg } else { t.p.muted }));
        if s.composer_width == 0. || s.composer_width >= 560. {
            tab = tab.child(text(a.label()).font(Type::LABEL).color(if active {
                fg
            } else {
                t.p.muted
            }))
        }
        tabs = tabs.child(if disabled {
            tab.disabled(true)
                .opacity(0.45)
                .help(if s.feed_results().next().is_none() {
                    "Make an image first"
                } else {
                    "Select an image in the feed first"
                })
        } else {
            tab.cursor(Cursor::Pointer)
                .on_press(move |s: &mut StudioApp| {
                    if a == ActionKind::Create {
                        s.detach_source()
                    } else if let Some(id) = &id {
                        s.arm_action(a, id, false)
                    }
                })
        });
    }
    if let Some(r) = src {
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
        } else {
            tabs = tabs.child(
                text(r.dimensions.map_or_else(
                    || "From take".into(),
                    |d| format!("From take · {} × {}", d.width, d.height),
                ))
                .font(Type::SMALL)
                .color(t.p.muted),
            );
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
            el().child(tabs)
        };
        deck = deck
            .child(source_bar.key("composer-source"))
            .child(el().w_full().h(1.).fill(t.p.line))
    } else {
        deck = deck.child(tabs)
    }

    // 1. Tag suggestions stay a quiet row of soft pills above the text.
    if !suggestions.is_empty() {
        let mut tag_row = row().w_full().h(26.0).gap(6.0).center_y().scroll_x();
        for (idx, sug) in suggestions.iter().enumerate() {
            let active = idx == s.tag_index.min(suggestions.len() - 1);
            let cat = category_name(sug.tag.category);
            let cnt = format_count(sug.tag.count);
            let label = format!("{}, {cnt}", sug.tag.name);
            tag_row = tag_row.child(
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
                    .fill(if active { t.p.accent_bg } else { t.p.canvas })
                    .hover(t.p.accent_bg)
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
        deck = deck.child(tag_row);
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
        .on_input_change(|s: &mut StudioApp, _| {
            s.tag_index = 0;
            s.sync_prompt_edits_to_workflow();
        })
        .on_input_key(|s: &mut StudioApp, ev, _| {
            if ev.key == Key::Tab {
                let sugs = s.current_tag_suggestions();
                if !sugs.is_empty() {
                    let idx = s.tag_index.min(sugs.len() - 1);
                    return s.accept_tag_suggestion(idx);
                }
            }
            if ev.is_command('\r') || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl)) {
                s.generate(scene_clock().now);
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
        .key("positive-prompt-field");

    if s.active_workflow()
        .is_some_and(|w| comfy_core::workflows::primary_prompt_target(&w.prompt).is_some())
    {
        deck = deck.child(
            el().key("prompt-field")
                .w_full()
                .child(rune::auto_grow(pos_input, 1, 6).px(2.0)),
        )
    }

    // 3. The negative prompt lives inside the same pill, under a hairline, once it has
    // content or the user asked for it.
    if (s.show_negative || !s.negative_edit.text.trim().is_empty())
        && s.active_workflow()
            .is_some_and(|w| comfy_core::workflows::negative_prompt_text(&w.prompt).is_some())
    {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Things to leave out", t.p.faint)
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_input_change(|s: &mut StudioApp, _| s.sync_prompt_edits_to_workflow())
            .on_input_key(|s: &mut StudioApp, ev, _| {
                if ev.is_command('\r') || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl)) {
                    s.generate(scene_clock().now);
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
            .key("negative-prompt-field");

        deck = deck.child(
            col()
                .w_full()
                .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
                .pt(8.0)
                .gap(2.0)
                .child(text("Avoid").font(Type::SMALL).color(t.p.faint))
                .child(rune::auto_grow(neg_input, 1, 4).px(2.0)),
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

    let lora_count = wf
        .as_ref()
        .map(|w| {
            w.prompt
                .iter()
                .filter(|(id, n)| {
                    is_lora_class(&n.class_type, &s.definitions) && !w.bypassed.contains(id)
                })
                .count()
        })
        .unwrap_or(0);

    // At narrow widths the model name truncates first, then the aspect label hides.
    let narrow = s.composer_width > 0.0 && s.composer_width < 620.0;
    let mut leading = row().min_w(0.0).gap(2.0).center_y();
    let mut wf_chip = ghost_button(
        t,
        "chip-workflow",
        "Workflow",
        s.open_chip.as_deref() == Some("workflow"),
        |s: &mut StudioApp| toggle_chip(s, "workflow"),
    )
    .child(icon(&icons::WORKFLOWS, 16.).color(t.p.muted));
    if s.composer_width == 0. || s.composer_width >= 680. {
        wf_chip = wf_chip.child(
            text(wf.as_ref().map_or("Workflow", |w| &w.name).to_string())
                .font(Type::LABEL)
                .color(t.p.muted),
        )
    }
    leading = leading.child(wf_chip);

    // Bring in an image of your own: it becomes a take you can edit, vary or animate.
    let adding = s.imports_pending > 0;
    let mut add_image = ghost_button(t, "chip-add-image", "Add an image", false, |_: &mut StudioApp| {})
        .help("Add an image (or drop or paste one)".to_string())
        .on_press_tx(|_: &mut StudioApp, tx| StudioApp::pick_images(tx))
        .child(icon(&icons::IMAGE, 16.).color(t.p.muted));
    if adding {
        add_image = add_image.child(text("Adding").font(Type::LABEL).color(t.p.muted));
    }
    leading = leading.child(add_image);

    if let Some(ref mc) = model_ctrl {
        let model_name = if s.run_disabled() == Some("Pick a model") {
            "Pick a model".into()
        } else {
            mc.value
                .as_str()
                .map(shorten_model_name)
                .unwrap_or_else(|| "Model".into())
        };
        let is_open = s.open_chip.as_deref() == Some("model");
        leading = leading.child(
            ghost_button(t, "chip-model", "Model", is_open, |s: &mut StudioApp| {
                toggle_chip(s, "model");
            })
            .min_w(0.0)
            .child(icon(&icons::CHIP, 14.0).color(if is_open {
                t.p.accent_text
            } else {
                t.p.muted
            }))
            .child(
                text(model_name)
                    .font(Type::LABEL)
                    .color(if is_open { t.p.accent_text } else { t.p.muted })
                    .truncate(),
            ),
        );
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
        let mut aspect_btn = ghost_button(t, "chip-size", "Size", is_open, |s: &mut StudioApp| {
            toggle_chip(s, "size")
        });
        aspect_btn = aspect_btn
            .child(
                el().size(rw, rh)
                    .radius(1.5)
                    .border(1.0, if is_open { t.p.accent_text } else { t.p.muted }),
            )
            .child(if narrow {
                el()
            } else {
                text(aspect_label(w, h))
                    .font(Type::LABEL)
                    .color(if is_open { t.p.accent_text } else { t.p.muted })
            });
        leading = leading.child(aspect_btn);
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
            leading = leading.child(
                ghost_button(
                    t,
                    &format!("chip-{id}"),
                    &value,
                    s.open_chip.as_deref() == Some(id),
                    move |s: &mut StudioApp| toggle_chip(s, id),
                )
                .child(text(value).font(Type::NUM).color(t.p.muted)),
            )
        }
    }
    if matches!(
        s.action,
        ActionKind::Create | ActionKind::Vary | ActionKind::Edit
    ) {
        leading = leading.child(
            ghost_button(
                t,
                "batch-runs-cycle",
                &format!("Batch size {}", s.batch_runs),
                false,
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
            .child(
                text(format!("\u{00d7} {}", s.batch_runs))
                    .font(Type::LABEL)
                    .color(t.p.muted),
            ),
        );
    }
    // Draft or Final. Draft lowers the sampler steps for this run only, so a quick look
    // and the keeper share one workflow.
    if steps_ctrl.is_some() {
        use comfy_core::models::Quality;
        let draft = s.quality == Quality::Draft;
        leading = leading.child(
            ghost_button(
                t,
                "chip-quality",
                &format!("Quality {}", s.quality.label()),
                draft,
                |s: &mut StudioApp| {
                    s.quality = match s.quality {
                        Quality::Draft => Quality::Final,
                        Quality::Final => Quality::Draft,
                    }
                },
            )
            .help(if draft {
                "Draft: fewer steps, for quick looks. Press for Final.".to_string()
            } else {
                "Final: the workflow's own steps. Press for Draft.".to_string()
            })
            .child(
                text(s.quality.label())
                    .font(Type::LABEL)
                    .color(if draft { t.p.accent_text } else { t.p.muted }),
            ),
        );
    }
    // Mark settings when a LoRA is active.
    let settings_open = s.open_chip.as_deref() == Some("settings");
    let mut settings_icon =
        row()
            .center_y()
            .child(icon(&icons::FILTER, 15.0).color(if settings_open {
                t.p.accent_text
            } else {
                t.p.muted
            }));
    if lora_count > 0 {
        settings_icon = settings_icon.child(
            el().size(5.0, 5.0)
                .radius(3.0)
                .fill(t.p.accent_text)
                .ml(-5.0)
                .mt(-10.0),
        );
    }
    let settings_btn = ghost_button(
        t,
        "chip-settings",
        "Settings",
        settings_open,
        |s: &mut StudioApp| toggle_chip(s, "settings"),
    )
    .child(settings_icon);
    leading = leading.child(settings_btn);

    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let queued = s.queue.len();
    let busy = is_running || queued > 0;

    let mut control_row = row()
        .w_full()
        .h(36.0)
        .gap(4.0)
        .center_y()
        .child(leading)
        .child(spacer());

    if busy {
        control_row = control_row.child(
            ghost_button(t, "stop-button", "Stop", false, |s: &mut StudioApp| {
                s.stop_runs();
            })
            .child(icon(&icons::STOP, 13.0).color(t.p.danger))
            .child(
                text(if queued > 1 {
                    format!("Stop ({queued})")
                } else {
                    "Stop".into()
                })
                .font(Type::LABEL)
                .color(t.p.danger),
            ),
        );
    }

    let offline = !s.demo_mode
        && matches!(
            s.connection,
            comfy_core::types::ConnectionState::Disconnected
                | comfy_core::types::ConnectionState::Denied
        );
    let reason = s.run_disabled();
    let gen_enabled = !offline && reason.is_none();
    let cta = s.action.cta();
    let generate_btn =
        row()
            .key("generate-button")
            .role("button")
            .label(cta)
            .help(reason.map(str::to_owned).unwrap_or_else(|| {
                format!("{cta} ({})", crate::shortcuts::format_chord("mod+enter"))
            }))
            .h(36.)
            .px(14.)
            .gap(6.)
            .center()
            .radius(18.0)
            .fill(if gen_enabled { t.p.accent } else { t.p.muted })
            .hover(if gen_enabled {
                t.p.accent_hover
            } else {
                t.p.muted
            })
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .child(if s.composer_width == 0. || s.composer_width >= 560. {
                text(cta).font(Type::LABEL).color(t.p.on_accent)
            } else {
                el()
            })
            .child(icon(&icons::SEND, 16.0).color(t.p.on_accent));
    let generate_btn = if gen_enabled {
        generate_btn
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut StudioApp| s.generate(scene_clock().now))
    } else {
        generate_btn
            .cursor(Cursor::NotAllowed)
            .disabled(true)
            .opacity(0.45)
    };
    control_row = control_row.child(generate_btn);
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
fn aspect_box(w: i64, h: i64) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w >= h {
        (18.0, (18.0 * h / w).max(8.0))
    } else {
        ((18.0 * w / h).max(8.0), 18.0)
    }
}

/// The ratio text on the aspect button: a named preset when the size matches one, else the
/// raw dimensions.
fn aspect_label(w: i64, h: i64) -> String {
    let presets: [(i64, i64, &str); 5] = [
        (1024, 1024, "1:1"),
        (896, 1152, "3:4"),
        (1152, 896, "4:3"),
        (1344, 768, "16:9"),
        (768, 1344, "9:16"),
    ];
    for (pw, ph, name) in presets {
        if w == pw && h == ph {
            return name.to_string();
        }
    }
    format!("{w} \u{00d7} {h}")
}

/// A quiet control-row button: transparent at rest, a `line`-toned hover fill, rounded
/// 10 px corners, Inter 13 `muted` text. The caller adds the icon and text children.
fn ghost_button(
    t: &StudioTheme,
    key: &str,
    label: &str,
    active: bool,
    on_click: impl Fn(&mut StudioApp) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(if active {
            t.p.accent_bg
        } else {
            Color::TRANSPARENT
        })
        .hover(t.p.ink.alpha(0.06))
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(on_click)
}

fn toggle_chip(s: &mut StudioApp, id: &str) {
    s.all_model_files = false;
    if s.open_chip.as_deref() == Some(id) {
        s.open_chip = None;
    } else {
        s.open_chip = Some(id.to_string());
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
fn settings_loras(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut items = col().w_full().gap(8.0);

    if let Some(wf) = s.active_workflow() {
        let lora_nodes: Vec<(String, String, f64, bool)> = wf
            .prompt
            .iter()
            .filter(|(_, n)| is_lora_class(&n.class_type, &s.definitions))
            .map(|(id, n)| {
                let name = n
                    .inputs
                    .get("lora_name")
                    .and_then(Value::as_str)
                    .unwrap_or("LoRA")
                    .to_string();
                let strength = n
                    .inputs
                    .get("strength_model")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0);
                let enabled = !wf.bypassed.contains(id);
                (id.clone(), name, strength, enabled)
            })
            .collect();

        if lora_nodes.is_empty() {
            items = items.child(
                text("No LoRAs in this workflow.")
                    .font(Type::SMALL)
                    .color(t.p.faint),
            );
        }

        for (nid, lora_name, strength, enabled) in lora_nodes {
            let nid_toggle = nid.clone();
            let nid_dec = nid.clone();
            let nid_inc = nid.clone();
            let nid_rm = nid.clone();
            let short = shorten_model_name(&lora_name);

            items = items.child(
                col()
                    .w_full()
                    .padding(8.0)
                    .gap(6.0)
                    .radius(StudioTheme::R_SM)
                    .fill(t.p.canvas)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(8.0)
                            .child(labeled_switch(t, enabled, &short, move |s| {
                                s.toggle_node_bypass(&nid_toggle);
                            }))
                            .child(text(short).font(Type::SMALL).color(if enabled {
                                t.p.ink
                            } else {
                                t.p.faint
                            }))
                            .child(spacer())
                            .child(
                                el().role("button")
                                    .label("Remove LoRA")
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
                    )
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(text("Strength").font(Type::SMALL).color(t.p.muted))
                            .child(spacer())
                            .child(step_button(t, "\u{2212}", move |s| {
                                let next = ((strength - 0.1) * 100.0).round() / 100.0;
                                s.update_control_value(&nid_dec, "strength_model", json!(next));
                            }))
                            .child(
                                text(format!("{strength:.2}"))
                                    .font(Type::SMALL)
                                    .color(t.p.ink),
                            )
                            .child(step_button(t, "+", move |s| {
                                let next = ((strength + 0.1) * 100.0).round() / 100.0;
                                s.update_control_value(&nid_inc, "strength_model", json!(next));
                            })),
                    ),
            );
        }
    }

    let available = lora_choices(&s.definitions);
    let add_section = if s.lora_add_open {
        let q = s.chip_search.text.trim().to_ascii_lowercase();
        let search = TextInput::new(&s.chip_search)
            .placeholder("Search LoRAs\u{2026}")
            .width(None)
            .on_edit(|s: &mut StudioApp| &mut s.chip_search)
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

/// One pinned control row inside the settings popover, carrying its old `chip-pin-*` key.
fn settings_pinned(s: &StudioApp, t: &StudioTheme, ctrl: &Control) -> El {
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
        ControlKind::Select => {
            let cur = ctrl.value.as_str().unwrap_or("").to_string();
            let mut list = col().w_full().gap(3.0);
            for opt in &ctrl.options {
                if let Some(name) = opt.as_str() {
                    let is_cur = name == cur;
                    let chosen = name.to_string();
                    let n = nid.clone();
                    let kname = kn.clone();
                    list = list.child(
                        row()
                            .role("button")
                            .cursor(Cursor::Pointer)
                            .w_full()
                            .px(8.0)
                            .py(5.0)
                            .radius(6.0)
                            .fill(if is_cur { t.p.accent_bg } else { t.p.canvas })
                            .on_press(move |s: &mut StudioApp| {
                                s.update_control_value(&n, &kname, json!(chosen));
                            })
                            .child(text(name.to_string()).font(Type::SMALL).color(t.p.ink)),
                    );
                }
            }
            col()
                .w_full()
                .gap(4.0)
                .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink))
                .child(
                    col()
                        .max_h(160.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(list),
                )
        }
        _ => row()
            .w_full()
            .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink)),
    };

    col().key(key).w_full().child(widget)
}

#[allow(clippy::too_many_arguments)]
fn mount_chip_popover(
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
    popups: &mut Vec<El>,
) {
    let k = &t.kit;
    let mut anchor_key = format!("chip-{open_id}");
    let mut body: Option<El> = None;

    match open_id {
        "workflow" => {
            let mut list = col().w(280.).gap(4.);
            for w in s.choices(s.action, s.source.as_deref()) {
                let id = w.id.clone();
                list = list.child(ui::menu_row(
                    &w.name,
                    w.source.label(),
                    id == s.active_workflow_id,
                    t,
                    move |s: &mut StudioApp| {
                        s.select_workflow(&id);
                        s.action_workflows.insert(s.action, id.clone());
                        s.preferences_dirty = true;
                        s.open_chip = None
                    },
                ))
            }
            body = Some(
                list.child(ui::button(
                    "Open in graph",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    |s: &mut StudioApp| s.open_composer_in_graph(),
                ))
                .child(ui::button(
                    "Manage workflows",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Md,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.page = crate::state::Page::Workflows;
                        s.open_chip = None
                    },
                )),
            )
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
        "model" => {
            if let Some(mc) = model_ctrl {
                let query = s.chip_search.text.trim().to_ascii_lowercase();
                let current = mc.value.as_str().unwrap_or("");
                let nid = mc.node_id.clone();
                let key_name = mc.key.clone();

                let mut list = col().w_full().gap(3.0);
                let family = if s.all_model_files {
                    comfy_core::capabilities::ModelFamily::Unknown
                } else {
                    wf.map(|w| s.capabilities(w).family)
                        .unwrap_or(comfy_core::capabilities::ModelFamily::Unknown)
                };
                let names = wf
                    .map(|w| s.model_choices(w, mc, family))
                    .unwrap_or_default();
                for name in names.iter() {
                    if !query.is_empty() && !name.to_ascii_lowercase().contains(&query) {
                        continue;
                    }
                    let is_cur = name == current;
                    let chosen = name.to_string();
                    let nid_c = nid.clone();
                    let key_c = key_name.clone();
                    list = list.child(
                        row()
                            .role("button")
                            .label(chosen.clone())
                            .cursor(Cursor::Pointer)
                            .w_full()
                            .px(8.0)
                            .py(6.0)
                            .gap(6.0)
                            .center_y()
                            .radius(8.0)
                            .fill(if is_cur { t.p.accent_bg } else { t.p.raised })
                            .on_press(move |s: &mut StudioApp| {
                                s.update_control_value(&nid_c, &key_c, json!(chosen));
                                s.open_chip = None;
                            })
                            .child(
                                text(shorten_model_name(name))
                                    .font(Type::SMALL)
                                    .color(if is_cur { t.p.accent_text } else { t.p.ink }),
                            )
                            .child(spacer())
                            .child(if is_cur {
                                icon(&icons::CHECK, 12.0).color(t.p.accent_text)
                            } else {
                                el()
                            }),
                    );
                }

                list = list.child(ui::button(
                    "Show all files",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| s.all_model_files = true,
                ));
                let search = TextInput::new(&s.chip_search)
                    .placeholder("Filter models\u{2026}")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.chip_search)
                    .build(k);

                // What this kind of model does, then the other kinds the workspace has
                // workflows for. A new family appears here from the model table alone.
                let profile = comfy_core::models::profile(family_of_current(s, wf, current));
                let mut tags = row().gap(4.0);
                for tag in profile.caps.tags() {
                    tags = tags.child(
                        row()
                            .h(20.0)
                            .px(7.0)
                            .center_y()
                            .radius(10.0)
                            .fill(t.p.hover)
                            .child(text(tag).font(Type::SMALL).color(t.p.muted)),
                    );
                }
                let mut others = col().w_full().gap(2.0);
                let mut any_other = false;
                for section in comfy_core::models::Section::ALL {
                    let in_section: Vec<_> = s
                        .workflows
                        .iter()
                        .filter(|w| Some(&w.id) != wf.map(|c| &c.id))
                        .filter(|w| comfy_core::models::profile(s.capabilities(w).family).section == section)
                        .take(4)
                        .collect();
                    if in_section.is_empty() {
                        continue;
                    }
                    any_other = true;
                    others = others.child(
                        text(section.label())
                            .font(Type::SMALL)
                            .color(t.p.faint)
                            .pt(6.0),
                    );
                    for w in in_section {
                        let id = w.id.clone();
                        let kind = comfy_core::models::profile(s.capabilities(w).family).name;
                        others = others.child(
                            row()
                                .key(format!("model-switch-{}", w.id))
                                .role("button")
                                .label(format!("Switch to {}", w.name))
                                .cursor(Cursor::Pointer)
                                .w_full()
                                .px(8.0)
                                .py(6.0)
                                .gap(6.0)
                                .center_y()
                                .radius(8.0)
                                .hover(t.p.hover)
                                .on_press(move |s: &mut StudioApp| {
                                    s.select_workflow(&id);
                                    s.open_chip = None;
                                })
                                .child(text(w.name.clone()).font(Type::SMALL).color(t.p.ink).truncate())
                                .child(spacer())
                                .child(text(kind).font(Type::SMALL).color(t.p.faint)),
                        );
                    }
                }
                body = Some(
                    col()
                        .w(300.0)
                        .max_h(460.0)
                        .gap(8.0)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .child(popover_label(t, "Model"))
                                .child(spacer())
                                .child(text(profile.name).font(Type::SMALL).color(t.p.faint)),
                        )
                        .child(tags)
                        .child(search)
                        .child(
                            col()
                                .w_full()
                                .min_h(0.0)
                                .max_h(220.0)
                                .scroll(ScrollSpec {
                                    stick_bottom: false,
                                })
                                .child(list),
                        )
                        .child(if any_other {
                            col()
                                .w_full()
                                .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
                                .pt(4.0)
                                .child(popover_label(t, "Other kinds"))
                                .child(
                                    col()
                                        .w_full()
                                        .max_h(150.0)
                                        .scroll(ScrollSpec { stick_bottom: false })
                                        .child(others),
                                )
                        } else {
                            el()
                        }),
                );
            }
        }
        "size" => {
            let cur_w = width_ctrl.and_then(|c| c.value.as_i64()).unwrap_or(1024);
            let cur_h = height_ctrl.and_then(|c| c.value.as_i64()).unwrap_or(1024);
            let presets: [(&str, i64, i64, f32, f32); 5] = [
                ("1:1", 1024, 1024, 18.0, 18.0),
                ("3:4", 896, 1152, 15.0, 20.0),
                ("4:3", 1152, 896, 20.0, 15.0),
                ("16:9", 1344, 768, 24.0, 14.0),
                ("9:16", 768, 1344, 14.0, 24.0),
            ];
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
            anchor_key = "chip-settings".to_string();
            let mut sections = col().w_full().gap(12.0);

            // Steps and CFG.
            let mut sc = col()
                .w_full()
                .gap(8.0)
                .child(popover_label(t, "Steps and CFG"));
            if let Some(steps) = steps_ctrl {
                sc = sc.child(settings_number(s, t, "chip-steps", steps));
            }
            let slots = wf.map(|w| {
                comfy_core::capabilities::action_controls(s.action, &w.prompt, all_controls)
            });
            if let Some(cfg) = if s.action == ActionKind::Edit {
                slots.as_ref().and_then(|s| s.guidance).or(cfg_ctrl)
            } else {
                cfg_ctrl.or_else(|| slots.as_ref().and_then(|s| s.guidance))
            } {
                sc = sc.child(settings_number(s, t, "chip-cfg", cfg));
            }
            if let Some(slots) = slots {
                if s.action == ActionKind::Create {
                    for c in [slots.sampler_name, slots.scheduler].into_iter().flatten() {
                        sc = sc.child(settings_pinned(s, t, c))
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
                        sc = sc.child(settings_pinned(s, t, c))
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
                        &["Random", "Fixed", "+1"],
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
                        pin_col = pin_col.child(settings_pinned(s, t, ctrl));
                    }
                    sections = sections.child(pin_col).child(section_divider(t));
                }
            }

            // Prompt toggles, then the footer link to the Tune drawer.
            sections = sections
                .child(switch_row(
                    t,
                    "settings-negative",
                    "Negative prompt",
                    s.show_negative,
                    |s: &mut StudioApp| s.show_negative = !s.show_negative,
                ))
                .child(switch_row(
                    t,
                    "auto-queue-toggle",
                    "Auto queue",
                    s.auto_queue,
                    |s: &mut StudioApp| s.auto_queue = !s.auto_queue,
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
                .child(
                    row()
                        .key("settings-interrupt-generate")
                        .role("button")
                        .label("Interrupt and generate")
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
                            s.interrupt_and_generate(scene_clock().now);
                        })
                        .child(
                            text("Interrupt and generate")
                                .font(Type::LABEL)
                                .color(t.p.muted),
                        ),
                );

            body = Some(
                col()
                    .w(340.0)
                    .max_h(440.0)
                    .min_h(0.0)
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
        }));
        let card = t.floating(
            col()
                .key("chip-popover")
                // A press on the popover's own padding must not reach the scrim.
                .on_press(|_: &mut StudioApp| {})
                .padding(14.0)
                .radius(StudioTheme::R_MD)
                .fill(t.p.raised)
                .child(content),
        );
        popups.push(popover::anchored(
            k,
            card,
            &anchor_key,
            Placement::TopStart,
            6.0,
        ));
    }
}

/// The family of the model file the workflow loads now, else the workflow's own.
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
