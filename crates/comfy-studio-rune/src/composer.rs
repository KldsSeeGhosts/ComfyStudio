use crate::controls::{format_num, pixel_step_btn, pixel_switch_el, shorten_model_name};
use crate::pixel_icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use comfy_core::tags::{adjust_prompt_weight, category_name, format_count};
use comfy_core::types::{Control, ControlKind, SeedMode};
use comfy_core::workflows::{controls_for, is_lora_class, lora_choices};
use rune::{
    Color, Cursor, El, Key, ScrollSpec, col, el, icon, row, scene_clock, spacer, text,
};
use rune_kit::{Placement, SegmentedControl, TextInput, popover, scrim};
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
        .px(14.0)
        .py(12.0)
        .gap(8.0)
        .radius(StudioTheme::R_LG)
        .fill(t.p.card)
        .border(
            1.0,
            if focused {
                t.p.coral.alpha(0.6)
            } else {
                t.p.line
            },
        )
        .box_shadow(t.soft_shadow())
        .on_layout(|s: &mut StudioApp, r: [f32; 4]| s.composer_width = r[2]);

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
                    .fill(if active { t.p.coral_bg } else { t.p.panel })
                    .hover(t.p.coral_bg)
                    .on_press(move |s: &mut StudioApp| {
                        s.accept_tag_suggestion(idx);
                    })
                    .child(
                        text(sug.tag.name.clone())
                            .font(Type::SMALL)
                            .color(if active { t.p.coral } else { t.p.ink }),
                    )
                    .child(text(format!("{cat} {cnt}")).font(Type::SMALL).color(t.p.faint)),
            );
        }
        deck = deck.child(tag_row);
    }

    // 2. The prompt is the only loud thing: Inter 16, one row when empty, growing to six.
    let pos_input = rune::text_input(&s.prompt_edit, Type::PROMPT)
        .w_full()
        .color(t.p.ink)
        .placeholder("Describe what you want to see", t.p.faint)
        .caret(t.p.coral, k.selection())
        .on_edit(|s: &mut StudioApp| &mut s.prompt_edit)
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

    deck = deck.child(rune::auto_grow(pos_input, 1, 6).px(2.0));

    // 3. The negative prompt lives inside the same pill, under a hairline, once it has
    // content or the user asked for it.
    if s.show_negative || !s.negative_edit.text.trim().is_empty() {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Things to leave out", t.p.faint)
            .caret(t.p.coral, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_input_change(|s: &mut StudioApp, _| s.sync_prompt_edits_to_workflow())
            .on_input_key(|s: &mut StudioApp, ev, _| {
                if ev.is_command('\r')
                    || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl))
                {
                    s.generate(scene_clock().now);
                    return true;
                }
                if (ev.mods.cmd || ev.mods.ctrl)
                    && (ev.key == Key::Up || ev.key == Key::Down)
                {
                    let delta = if ev.key == Key::Up { 0.1 } else { -0.1 };
                    let caret = s.negative_edit.focus.min(s.negative_edit.text.len());
                    let (text, caret) =
                        adjust_prompt_weight(&s.negative_edit.text, caret, delta);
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
    let wf = s.active_workflow().cloned();
    let controls = wf
        .as_ref()
        .map(|w| controls_for(&w.prompt, &s.definitions))
        .unwrap_or_default();

    let model_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
        .cloned();
    let width_ctrl = controls.iter().find(|c| c.key == "width").cloned();
    let height_ctrl = controls.iter().find(|c| c.key == "height").cloned();
    let steps_ctrl = controls.iter().find(|c| c.key == "steps").cloned();
    let cfg_ctrl = controls.iter().find(|c| c.key == "cfg").cloned();
    let seed_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"))
        .cloned();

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

    if let Some(ref mc) = model_ctrl {
        let model_name = mc
            .value
            .as_str()
            .map(shorten_model_name)
            .unwrap_or_else(|| "Model".into());
        let is_open = s.open_chip.as_deref() == Some("model");
        leading = leading.child(
            ghost_button(t, "chip-model", "Model", is_open, |s: &mut StudioApp| {
                toggle_chip(s, "model");
            })
            .min_w(0.0)
            .child(
                icon(&pixel_icons::CHIP, 14.0)
                    .color(if is_open { t.p.coral } else { t.p.muted }),
            )
            .child(
                text(model_name)
                    .font(Type::LABEL)
                    .color(if is_open { t.p.coral } else { t.p.muted })
                    .truncate(),
            ),
        );
    }

    if width_ctrl.is_some() || height_ctrl.is_some() {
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
        let mut aspect_btn = ghost_button(
            t,
            "chip-size",
            "Size",
            is_open,
            |s: &mut StudioApp| toggle_chip(s, "size"),
        );
        aspect_btn = aspect_btn
            .child(
                el().size(rw, rh)
                    .radius(1.5)
                    .border(1.0, if is_open { t.p.coral } else { t.p.muted }),
            )
            .child(if narrow {
                el()
            } else {
                text(aspect_label(w, h))
                    .font(Type::LABEL)
                    .color(if is_open { t.p.coral } else { t.p.muted })
            });
        leading = leading.child(aspect_btn);
    }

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
            },
        )
        .child(
            text(format!("\u{00d7} {}", s.batch_runs))
                .font(Type::LABEL)
                .color(t.p.muted),
        ),
    );

    // The settings button carries a coral dot while LoRAs are active, the cheap signal.
    let settings_open = s.open_chip.as_deref() == Some("settings");
    let mut settings_icon = row().center_y().child(
        icon(&pixel_icons::FILTER, 15.0)
            .color(if settings_open { t.p.coral } else { t.p.muted }),
    );
    if lora_count > 0 {
        settings_icon = settings_icon.child(
            el().size(5.0, 5.0)
                .radius(3.0)
                .fill(t.p.coral)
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
            .child(icon(&pixel_icons::STOP, 13.0).color(t.p.danger))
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
    let gen_enabled = !offline;
    let generate_btn = row()
        .key("generate-button")
        .role("button")
        .label("Generate")
        .help(format!(
            "Generate ({})",
            crate::shortcuts::format_chord("mod+enter")
        ))
        .size(36.0, 36.0)
        .center()
        .radius(18.0)
        .fill(if gen_enabled { t.p.coral } else { t.p.muted })
        .hover(if gen_enabled {
            t.p.coral.mix(t.p.ink, 0.12)
        } else {
            t.p.muted
        })
        .focus_ring(2.0, 1.0, t.p.coral)
        .child(icon(&pixel_icons::SEND, 16.0).color(t.p.on_coral));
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
            model_ctrl.as_ref(),
            width_ctrl.as_ref(),
            height_ctrl.as_ref(),
            steps_ctrl.as_ref(),
            cfg_ctrl.as_ref(),
            seed_ctrl.as_ref(),
            &controls,
            wf.as_ref(),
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
            t.p.coral_bg
        } else {
            Color::TRANSPARENT
        })
        .hover(t.p.ink.alpha(0.06))
        .focus_ring(2.0, 1.0, t.p.coral)
        .on_press(on_click)
}

fn toggle_chip(s: &mut StudioApp, id: &str) {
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
            .map(|w| controls_for(&w.prompt, &s.definitions))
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
        .child(pixel_switch_el(t, on, label, on_toggle))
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
fn settings_number(t: &StudioTheme, key: &str, ctrl: &Control) -> El {
    let val = ctrl.value.as_f64().unwrap_or(0.0);
    let step = ctrl
        .step
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(if val.fract() == 0.0 && ctrl.key != "cfg" && ctrl.key != "denoise" {
            1.0
        } else {
            0.5
        });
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

    let mut ticks = row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .clip_rounded(3.0)
        .fill(t.p.line);
    const TICKS: usize = 12;
    let frac = if max > min {
        ((val - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let active_ticks = (frac * TICKS as f64).round() as usize;
    for i in 0..TICKS {
        let tick_val = min + (max - min) * (i as f64 + 1.0) / TICKS as f64;
        let rounded = snap_step(tick_val, step, min, max);
        let n = nid.clone();
        let kname = kn.clone();
        let label = format!("Set {}", ctrl.label);
        ticks = ticks.child(
            el().role("button")
                .label(label)
                .cursor(Cursor::Pointer)
                .grow(1.0)
                .h(6.0)
                .fill(if i < active_ticks {
                    t.p.slider_fill
                } else {
                    rune::Color::TRANSPARENT
                })
                .on_press(move |s: &mut StudioApp| {
                    s.update_control_value(&n, &kname, rounded.clone());
                }),
        );
    }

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
                .child(pixel_step_btn(t, "\u{2212}", move |s| {
                    let next = (val - step).max(min);
                    s.update_control_value(&nid_dec, &kn_dec, snap_step(next, step, min, max));
                }))
                .child(
                    el().min_w(40.0)
                        .center()
                        .child(text(format_num(val)).font(Type::SMALL).color(t.p.ink)),
                )
                .child(pixel_step_btn(t, "+", move |s| {
                    let next = (val + step).min(max);
                    s.update_control_value(&nid_inc, &kn_inc, snap_step(next, step, min, max));
                })),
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
                    .fill(t.p.panel)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(8.0)
                            .child(pixel_switch_el(t, enabled, &short, move |s| {
                                s.toggle_node_bypass(&nid_toggle);
                            }))
                            .child(
                                text(short)
                                    .font(Type::SMALL)
                                    .color(if enabled { t.p.ink } else { t.p.faint }),
                            )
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
                                    .child(
                                        icon(&pixel_icons::TRASH, 12.0).color(t.p.muted),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(text("Strength").font(Type::SMALL).color(t.p.muted))
                            .child(spacer())
                            .child(pixel_step_btn(t, "\u{2212}", move |s| {
                                let next = ((strength - 0.1) * 100.0).round() / 100.0;
                                s.update_control_value(
                                    &nid_dec,
                                    "strength_model",
                                    json!(next),
                                );
                            }))
                            .child(
                                text(format!("{strength:.2}"))
                                    .font(Type::SMALL)
                                    .color(t.p.ink),
                            )
                            .child(pixel_step_btn(t, "+", move |s| {
                                let next = ((strength + 0.1) * 100.0).round() / 100.0;
                                s.update_control_value(
                                    &nid_inc,
                                    "strength_model",
                                    json!(next),
                                );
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
                    .fill(t.p.panel)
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
        col()
            .w_full()
            .gap(6.0)
            .child(search)
            .child(
                col()
                    .w_full()
                    .max_h(140.0)
                    .scroll(ScrollSpec { stick_bottom: false })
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
            .fill(t.p.panel)
            .hover(t.p.ink.alpha(0.06))
            .center()
            .gap(6.0)
            .on_press(|s: &mut StudioApp| {
                s.lora_add_open = true;
                s.chip_search.replace_text("");
            })
            .child(icon(&pixel_icons::PLUS, 12.0).color(t.p.ink))
            .child(text("Add LoRA").font(Type::SMALL).color(t.p.ink))
    } else {
        el()
    };

    col().w_full().gap(8.0).child(items).child(add_section)
}

/// One pinned control row inside the settings popover, carrying its old `chip-pin-*` key.
fn settings_pinned(t: &StudioTheme, ctrl: &Control) -> El {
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
                .child(pixel_switch_el(t, flag, &ctrl.label, move |s| {
                    s.update_control_value(&n, &kname, json!(!flag));
                }))
        }
        ControlKind::Number => settings_number(t, &key, ctrl),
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
                            .fill(if is_cur { t.p.coral_bg } else { t.p.panel })
                            .on_press(move |s: &mut StudioApp| {
                                s.update_control_value(&n, &kname, json!(chosen));
                            })
                            .child(
                                text(name.to_string()).font(Type::SMALL).color(t.p.ink),
                            ),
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
                        .scroll(ScrollSpec { stick_bottom: false })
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
        "model" => {
            if let Some(mc) = model_ctrl {
                let query = s.chip_search.text.trim().to_ascii_lowercase();
                let current = mc.value.as_str().unwrap_or("");
                let nid = mc.node_id.clone();
                let key_name = mc.key.clone();

                let mut list = col().w_full().gap(3.0);
                for opt in &mc.options {
                    let Some(name) = opt.as_str() else {
                        continue;
                    };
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
                            .fill(if is_cur { t.p.coral_bg } else { t.p.card })
                            .on_press(move |s: &mut StudioApp| {
                                s.update_control_value(&nid_c, &key_c, json!(chosen));
                                s.open_chip = None;
                            })
                            .child(
                                text(shorten_model_name(name))
                                    .font(Type::SMALL)
                                    .color(if is_cur { t.p.coral } else { t.p.ink }),
                            )
                            .child(spacer())
                            .child(if is_cur {
                                icon(&pixel_icons::CHECK, 12.0).color(t.p.coral)
                            } else {
                                el()
                            }),
                    );
                }

                let search = TextInput::new(&s.chip_search)
                    .placeholder("Filter models\u{2026}")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.chip_search)
                    .build(k);

                body = Some(
                    col()
                        .w(280.0)
                        .max_h(320.0)
                        .gap(8.0)
                        .child(popover_label(t, "Model"))
                        .child(search)
                        .child(
                            col()
                                .w_full()
                                .min_h(0.0)
                                .max_h(220.0)
                                .scroll(ScrollSpec { stick_bottom: false })
                                .child(list),
                        ),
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
                        .fill(if active { t.p.coral_bg } else { t.p.panel })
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
                                .border(1.0, if active { t.p.coral } else { t.p.ink })
                                .fill(if active {
                                    t.p.coral.alpha(0.25)
                                } else {
                                    t.p.line
                                }),
                        )
                        .child(
                            text(lbl)
                                .font(Type::SMALL)
                                .color(if active { t.p.coral } else { t.p.ink }),
                        ),
                );
            }

            let mut dims_col = col().w_full().gap(8.0);
            if let Some(wc) = width_ctrl {
                dims_col = dims_col.child(settings_number(t, "size-w", wc));
            }
            if let Some(hc) = height_ctrl {
                dims_col = dims_col.child(settings_number(t, "size-h", hc));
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
                sc = sc.child(settings_number(t, "chip-steps", steps));
            }
            if let Some(cfg) = cfg_ctrl {
                sc = sc.child(settings_number(t, "chip-cfg", cfg));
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
                    SegmentedControl::new(&["Random", "Fixed", "+1"], Some(seed_idx))
                        .label("Seed mode")
                        .width(None)
                        .on_pick(|s: &mut StudioApp, idx, _| {
                            s.seed_mode = match idx {
                                0 => SeedMode::Random,
                                1 => SeedMode::Fixed,
                                _ => SeedMode::Increment,
                            };
                        })
                        .build(k),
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
                        .child(pixel_step_btn(t, "Rnd", move |s| {
                            let r = (scene_clock().now * 1_000_000.0) as i64 & 0x7fff_ffff;
                            s.chip_number_edit.replace_text(&r.to_string());
                            s.update_control_value(&nid_rnd, &key_rnd, json!(r));
                        })),
                );
            }
            sections = sections.child(seed_section).child(section_divider(t));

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
                        pin_col = pin_col.child(settings_pinned(t, ctrl));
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
                    "Select new images as they finish",
                    s.follow_latest,
                    |s: &mut StudioApp| {
                        s.follow_latest = !s.follow_latest;
                        if s.follow_latest
                            && let Some(id) = s.results.first().map(|r| r.id.clone())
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
                        .child(icon(&pixel_icons::CHEVRON_RIGHT, 12.0).color(t.p.faint)),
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
                    .scroll(ScrollSpec { stick_bottom: false })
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
                .fill(t.p.card)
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
