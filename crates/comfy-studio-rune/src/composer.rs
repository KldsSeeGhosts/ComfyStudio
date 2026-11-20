use crate::controls::{
    compact_number_row, format_num, pixel_step_btn, pixel_switch_el, shorten_model_name,
};
use crate::pixel_icons;
use crate::shortcuts::format_chord;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use comfy_core::tags::{adjust_prompt_weight, category_name, format_count};
use comfy_core::types::{Control, ControlKind, SeedMode};
use comfy_core::workflows::{controls_for, is_lora_class, lora_choices};
use rune::{
    Cursor, El, Icon, Key, ScrollSpec, col, el, icon, row, scene_clock, spacer, text,
};
use rune_kit::{Placement, Popover, SegmentedControl, TextInput, popover, scrim};
use serde_json::{Value, json};

/// The floating composer under the stage: tag suggestions, the prompt fields, the chip row
/// and the run controls. Returns the card and, when a chip or menu popover is open, the
/// overlay to mount in the layer vec.
pub fn build_composer(s: &StudioApp, t: &StudioTheme) -> (El, Option<El>) {
    let k = &t.kit;
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let suggestions = s.current_tag_suggestions();
    let focused = s.prompt_edit.focused || s.negative_edit.focused;
    let mut popups: Vec<El> = Vec::new();

    let mut deck = col()
        .key("prompt-composer")
        .w_full()
        .max_w(880.0)
        .padding(12.0)
        .gap(8.0)
        .radius(6.0)
        .fill(t.p.card)
        .border(2.0, if focused { t.p.coral } else { t.p.frame })
        .box_shadow(t.hard_shadow());

    // 1. Tag suggestions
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
                    .label(label.clone())
                    .cursor(Cursor::Pointer)
                    .h(24.0)
                    .px(8.0)
                    .gap(5.0)
                    .center_y()
                    .radius(4.0)
                    .fill(if active { t.p.coral_bg } else { t.p.panel })
                    .border(1.0, if active { t.p.coral } else { t.p.frame })
                    .on_press(move |s: &mut StudioApp| {
                        s.accept_tag_suggestion(idx);
                    })
                    .child(
                        text(sug.tag.name.clone())
                            .font(Type::PX)
                            .color(t.p.ink),
                    )
                    .child(
                        text(format!("{cat} {cnt}"))
                            .font(Type::PX)
                            .color(t.p.faint),
                    ),
            );
        }
        deck = deck.child(tag_row);
    }

    // 2. Positive prompt (Type::PROMPT, auto-grows 2 to 6 rows)
    let pos_input = rune::text_input(&s.prompt_edit, Type::PROMPT)
        .w_full()
        .color(t.p.ink)
        .placeholder(
            "Describe the image, lighting, composition, or type Danbooru tags\u{2026}",
            t.p.faint,
        )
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

    let pos_area = rune::auto_grow(pos_input, 2, 6).px(2.0).py(2.0);
    deck = deck.child(pos_area);

    // Negative prompt, collapsed behind the AVOID chip until it is needed.
    if s.show_negative {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder(
                "Optional: what to avoid (blurry, watermark, artifacts)",
                t.p.faint,
            )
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
                if (ev.mods.cmd || ev.mods.ctrl) && (ev.key == Key::Up || ev.key == Key::Down)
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
            row()
                .w_full()
                .gap(8.0)
                .px(8.0)
                .py(6.0)
                .radius(4.0)
                .fill(t.p.panel)
                .border(1.0, t.p.field_line)
                .center_y()
                .child(text("AVOID").font(Type::PX_LABEL).color(t.p.muted))
                .child(rune::auto_grow(neg_input, 1, 3).grow(1.0)),
        );
    }

    // 3. Chip row: the generation settings the workflow exposes, each opening a small
    // popover anchored to the chip.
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
    let total_lora_nodes = wf
        .as_ref()
        .map(|w| {
            w.prompt
                .iter()
                .filter(|(_, n)| is_lora_class(&n.class_type, &s.definitions))
                .count()
        })
        .unwrap_or(0);

    let mut chips = row().grow(1.0).h(30.0).min_w(0.0).gap(6.0).center_y().scroll_x();

    // Model chip
    if let Some(ref mc) = model_ctrl {
        let model_name = mc
            .value
            .as_str()
            .map(shorten_model_name)
            .unwrap_or_else(|| "Model".into());
        let is_open = s.open_chip.as_deref() == Some("model");
        chips = chips.child(composer_chip(
            t,
            "chip-model",
            &pixel_icons::CHIP,
            model_name,
            is_open,
            |s: &mut StudioApp| toggle_chip(s, "model", None),
        ));
    }

    // LoRAs chip
    {
        let lora_label = if total_lora_nodes == 0 {
            "LORAS".to_string()
        } else if lora_count == 1 {
            "1 LORA".to_string()
        } else {
            format!("{lora_count} LORAS")
        };
        let is_open = s.open_chip.as_deref() == Some("loras");
        chips = chips.child(composer_chip(
            t,
            "chip-loras",
            &pixel_icons::PLUS,
            lora_label,
            is_open,
            |s: &mut StudioApp| toggle_chip(s, "loras", None),
        ));
    }

    // Size chip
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
        chips = chips.child(composer_chip(
            t,
            "chip-size",
            &pixel_icons::GRID,
            format!("{w}\u{00d7}{h}"),
            is_open,
            |s: &mut StudioApp| toggle_chip(s, "size", None),
        ));
    }

    // Steps chip
    if let Some(ref sc) = steps_ctrl {
        let steps_v = sc.value.as_f64().unwrap_or(28.0);
        let steps_str = format_num(steps_v);
        let init = steps_str.clone();
        let is_open = s.open_chip.as_deref() == Some("steps");
        chips = chips.child(composer_chip(
            t,
            "chip-steps",
            &pixel_icons::BOLT,
            format!("{steps_str} STEPS"),
            is_open,
            move |s: &mut StudioApp| toggle_chip(s, "steps", Some(init.clone())),
        ));
    }

    // CFG chip
    if let Some(ref cc) = cfg_ctrl {
        let cfg_v = cc.value.as_f64().unwrap_or(6.5);
        let cfg_str = format_num(cfg_v);
        let init = cfg_str.clone();
        let is_open = s.open_chip.as_deref() == Some("cfg");
        chips = chips.child(composer_chip(
            t,
            "chip-cfg",
            &pixel_icons::FILTER,
            format!("CFG {cfg_str}"),
            is_open,
            move |s: &mut StudioApp| toggle_chip(s, "cfg", Some(init.clone())),
        ));
    }

    // Seed chip
    {
        let seed_val = seed_ctrl
            .as_ref()
            .and_then(|c| {
                c.value
                    .as_u64()
                    .or_else(|| c.value.as_i64().and_then(|v| u64::try_from(v).ok()))
            })
            .unwrap_or(0);
        let seed_label = match s.seed_mode {
            SeedMode::Random => "RANDOM".to_string(),
            SeedMode::Fixed => format!("FIXED {seed_val}"),
            SeedMode::Increment => "+1".to_string(),
        };
        let init = seed_val.to_string();
        let is_open = s.open_chip.as_deref() == Some("seed");
        chips = chips.child(composer_chip(
            t,
            "chip-seed",
            &pixel_icons::BRANCH,
            seed_label,
            is_open,
            move |s: &mut StudioApp| toggle_chip(s, "seed", Some(init.clone())),
        ));
    }

    // Pinned controls as extra chips
    if let Some(ref w) = wf {
        for ctrl in &controls {
            if !w.pinned.contains(&ctrl.id) {
                continue;
            }
            if matches!(
                ctrl.key.as_str(),
                "ckpt_name"
                    | "unet_name"
                    | "model_name"
                    | "width"
                    | "height"
                    | "steps"
                    | "cfg"
                    | "seed"
                    | "noise_seed"
            ) {
                continue;
            }
            let chip_id = format!("pin:{}", ctrl.id);
            let chip_key = format!("chip-pin-{}", ctrl.id);
            let is_open = s.open_chip.as_deref() == Some(chip_id.as_str());
            let val_text = match ctrl.kind {
                ControlKind::Boolean => {
                    let on = ctrl.value.as_bool().unwrap_or(false);
                    format!("{}: {}", ctrl.label, if on { "ON" } else { "OFF" })
                }
                ControlKind::Number => {
                    let v = ctrl.value.as_f64().unwrap_or(0.0);
                    format!("{}: {}", ctrl.label, format_num(v))
                }
                ControlKind::Select => {
                    let v = ctrl.value.as_str().unwrap_or("-");
                    format!("{}: {}", ctrl.label, shorten_model_name(v))
                }
                _ => ctrl.label.clone(),
            };
            let init_num = ctrl.value.as_f64().map(format_num);
            chips = chips.child(composer_chip(
                t,
                &chip_key,
                &pixel_icons::PIN_ON,
                val_text,
                is_open,
                move |s: &mut StudioApp| toggle_chip(s, &chip_id, init_num.clone()),
            ));
        }
    }

    // Negative prompt toggle ("AVOID")
    let neg_toggle = row()
        .key("toggle-negative")
        .role("button")
        .label(if s.show_negative {
            "Hide negative prompt"
        } else {
            "Negative prompt"
        })
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(4.0)
        .fill(if s.show_negative { t.p.coral_bg } else { t.p.panel })
        .border(1.0, if s.show_negative { t.p.coral } else { t.p.line })
        .on_press(|s: &mut StudioApp| s.show_negative = !s.show_negative)
        .child(
            text("AVOID")
                .font(Type::PX_LABEL)
                .color(if s.show_negative { t.p.coral } else { t.p.muted }),
        );

    // TUNE chip (wrench icon): opens the controls drawer.
    let tune_chip = composer_chip(
        t,
        "chip-tune",
        &pixel_icons::WRENCH,
        "TUNE",
        s.tune_drawer_open,
        |s: &mut StudioApp| {
            s.open_chip = None;
            s.tune_drawer_open = !s.tune_drawer_open;
        },
    );

    let chip_bar = row()
        .w_full()
        .h(30.0)
        .gap(6.0)
        .center_y()
        .child(chips)
        .child(neg_toggle)
        .child(tune_chip);
    deck = deck.child(chip_bar);

    // 4. Trailing controls: batch stepper, auto queue toggle, Generate / Stop
    let batch_chip = row()
        .key("batch-runs-cycle")
        .role("button")
        .label(format!("Batch size {}", s.batch_runs))
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .fill(t.p.panel)
        .border(1.0, t.p.line)
        .on_press(|s: &mut StudioApp| {
            s.batch_runs = match s.batch_runs {
                1 => 2,
                2 => 4,
                _ => 1,
            };
        })
        .child(text(format!("\u{00d7}{}", s.batch_runs)).font(Type::PX).color(t.p.ink));

    let auto_chip = row()
        .key("auto-queue-toggle")
        .role("button")
        .label("Auto queue")
        .cursor(Cursor::Pointer)
        .size(28.0, 28.0)
        .center()
        .radius(4.0)
        .fill(if s.auto_queue { t.p.coral_bg } else { t.p.panel })
        .border(1.0, if s.auto_queue { t.p.coral } else { t.p.line })
        .on_press(|s: &mut StudioApp| s.auto_queue = !s.auto_queue)
        .child(
            icon(&pixel_icons::RELOAD, 13.0)
                .color(if s.auto_queue { t.p.coral } else { t.p.muted }),
        );

    // SwarmUI's run controls: Generate always queues another run (also while one is live), a
    // separate interrupt button stops the queue, and a menu holds Generate forever and
    // Interrupt and generate.
    let generate_btn = row()
        .key("generate-button")
        .role("button")
        .label("Generate")
        .cursor(Cursor::Pointer)
        .h(32.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(4.0)
        .fill(t.p.coral)
        .border(2.0, t.p.frame)
        .box_shadow(t.hard_shadow())
        .on_press(|s: &mut StudioApp| s.generate(scene_clock().now))
        .child(text("Generate").font(Type::LABEL).color(t.p.on_coral))
        .child(
            row()
                .px(5.0)
                .py(2.0)
                .radius(3.0)
                .border(1.0, t.p.on_coral.alpha(0.45))
                .child(text(format_chord("mod+enter")).font(Type::PX).color(t.p.on_coral)),
        );

    let menu_trigger = row()
        .key("generate-menu")
        .role("button")
        .label("More generate options")
        .cursor(Cursor::Pointer)
        .size(28.0, 32.0)
        .center()
        .radius(4.0)
        .fill(if s.generate_menu_open { t.p.coral_bg } else { t.p.panel })
        .border(1.0, if s.generate_menu_open { t.p.coral } else { t.p.line })
        .on_press(|s: &mut StudioApp| s.generate_menu_open = !s.generate_menu_open)
        .child(icon(&pixel_icons::CHEVRON_UP, 12.0).color(t.p.ink));
    let menu_item = |key: &str, label: &str, detail: &str, checked: bool, f: fn(&mut StudioApp)| {
        row()
            .key(key)
            .role("menuitem")
            .label(label)
            .cursor(Cursor::Pointer)
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(8.0)
            .center_y()
            .radius(4.0)
            .hover(t.p.coral_bg)
            .on_press(move |s: &mut StudioApp| {
                f(s);
                s.generate_menu_open = false;
            })
            .child(
                el().size(12.0, 12.0).child(if checked {
                    icon(&pixel_icons::CHECK, 12.0).color(t.p.coral)
                } else {
                    el()
                }),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(label.to_string()).font(Type::SMALL).color(t.p.ink))
                    .child(text(detail.to_string()).font(Type::SMALL).color(t.p.faint)),
            )
    };
    let menu_body = col()
        .w(260.0)
        .gap(2.0)
        .child(menu_item(
            "menu-generate-forever",
            "Generate forever",
            "Queue a new run each time the queue empties.",
            s.auto_queue,
            |s| s.auto_queue = !s.auto_queue,
        ))
        .child(menu_item(
            "menu-interrupt-generate",
            "Interrupt and generate",
            "Stop what is running, then start this prompt.",
            false,
            |s| {
                s.interrupt_and_generate(scene_clock().now);
            },
        ));
    let generate_menu = Popover::new("generate-menu-popover")
        .trigger(menu_trigger)
        .placement(Placement::Top)
        .open(s.generate_menu_open)
        .on_close(|s: &mut StudioApp| s.generate_menu_open = false)
        .child(menu_body)
        .build(k, &mut popups);

    let interrupt_btn = row()
        .key("stop-button")
        .role("button")
        .label("Interrupt")
        .cursor(Cursor::Pointer)
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.p.danger_bg)
        .border(2.0, t.p.danger)
        .on_press(|s: &mut StudioApp| s.stop_runs())
        .child(icon(&pixel_icons::CLOSE, 12.0).color(t.p.danger))
        .child(
            text(if s.queue.len() > 1 {
                format!("{} QUEUED", s.queue.len())
            } else {
                "STOP".into()
            })
            .font(Type::PX)
            .color(t.p.danger),
        );

    // Left side of the row: a quiet reminder that Generate forever is on.
    let mut status = row().center_y().gap(6.0);
    if s.auto_queue {
        status = status.child(
            t.outlined(
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(3.0)
                    .gap(5.0)
                    .center_y()
                    .child(icon(&pixel_icons::RELOAD, 11.0).color(t.p.coral))
                    .child(text("FOREVER").font(Type::PX).color(t.p.coral)),
            ),
        );
    }

    let mut bottom_row = row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(status)
        .child(spacer())
        .child(auto_chip)
        .child(batch_chip);
    if is_running {
        bottom_row = bottom_row.child(interrupt_btn);
    }
    let bottom_row = bottom_row.child(generate_btn).child(generate_menu);
    let deck = deck.child(bottom_row);

    // The open chip's popover. A popover only mounts when its chip is visible, so the
    // anchor key always resolves; nothing is ever orphaned at (0, 0).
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

fn composer_chip(
    t: &StudioTheme,
    key: &str,
    glyph: &'static Icon,
    label_text: impl Into<String>,
    active: bool,
    on_click: impl Fn(&mut StudioApp) + 'static,
) -> El {
    let fg = if active { t.p.coral } else { t.p.ink };
    let bg = if active { t.p.coral_bg } else { t.p.panel };
    let border = if active { t.p.coral } else { t.p.line };
    let txt: String = label_text.into();
    row()
        .key(key)
        .role("button")
        .label(txt.clone())
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(8.0)
        .gap(5.0)
        .center_y()
        .radius(4.0)
        .fill(bg)
        .border(1.0, border)
        .on_press(on_click)
        .child(icon(glyph, 13.0).color(if active { t.p.coral } else { t.p.muted }))
        .child(text(txt).font(Type::PX).color(fg))
}

fn toggle_chip(s: &mut StudioApp, id: &str, initial_number: Option<String>) {
    if s.open_chip.as_deref() == Some(id) {
        s.open_chip = None;
    } else {
        s.open_chip = Some(id.to_string());
        s.chip_search.replace_text("");
        s.lora_add_open = false;
        if let Some(num) = initial_number {
            s.chip_number_edit.replace_text(&num);
        }
    }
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
                            .radius(4.0)
                            .fill(if is_cur { t.p.coral_bg } else { t.p.card })
                            .border(1.0, if is_cur { t.p.coral } else { t.p.line })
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
                        .child(text("MODEL").font(Type::PX_LABEL).color(t.p.muted))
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
        "loras" => {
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

                let mut items = col().w_full().gap(8.0);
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
                            .radius(4.0)
                            .fill(t.p.panel)
                            .border(1.0, t.p.line)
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
                                            .size(22.0, 22.0)
                                            .radius(4.0)
                                            .center()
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
                                    .child(text("STRENGTH").font(Type::PX_LABEL).color(t.p.muted))
                                    .child(spacer())
                                    .child(pixel_step_btn(t, "\u{2212}", move |s| {
                                        let next =
                                            ((strength - 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(
                                            &nid_dec,
                                            "strength_model",
                                            json!(next),
                                        );
                                    }))
                                    .child(
                                        text(format!("{strength:.2}"))
                                            .font(Type::PX)
                                            .color(t.p.ink),
                                    )
                                    .child(pixel_step_btn(t, "+", move |s| {
                                        let next =
                                            ((strength + 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(
                                            &nid_inc,
                                            "strength_model",
                                            json!(next),
                                        );
                                    })),
                            ),
                    );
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
                                .radius(4.0)
                                .fill(t.p.panel)
                                .border(1.0, t.p.line)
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
                    t.outlined(
                        row()
                            .role("button")
                            .label("Add LoRA")
                            .cursor(Cursor::Pointer)
                            .w_full()
                            .h(28.0)
                            .radius(4.0)
                            .fill(t.p.panel)
                            .center()
                            .gap(6.0)
                            .on_press(|s: &mut StudioApp| {
                                s.lora_add_open = true;
                                s.chip_search.replace_text("");
                            })
                            .child(icon(&pixel_icons::PLUS, 12.0).color(t.p.ink))
                            .child(text("ADD LORA").font(Type::PX_LABEL).color(t.p.ink)),
                    )
                } else {
                    el()
                };

                body = Some(
                    col()
                        .w(310.0)
                        .gap(8.0)
                        .child(text("LORAS").font(Type::PX_LABEL).color(t.p.muted))
                        .child(items)
                        .child(add_section),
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
                        .radius(4.0)
                        .fill(if active { t.p.coral_bg } else { t.p.panel })
                        .border(1.0, if active { t.p.coral } else { t.p.frame })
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
                                .font(Type::PX)
                                .color(if active { t.p.coral } else { t.p.ink }),
                        ),
                );
            }

            let mut dims_col = col().w_full().gap(6.0);
            if let Some(wc) = width_ctrl {
                dims_col = dims_col.child(compact_number_row(t, wc, "W"));
            }
            if let Some(hc) = height_ctrl {
                dims_col = dims_col.child(compact_number_row(t, hc, "H"));
            }

            body = Some(
                col()
                    .w(290.0)
                    .gap(10.0)
                    .child(text("ASPECT & SIZE").font(Type::PX_LABEL).color(t.p.muted))
                    .child(tiles)
                    .child(dims_col),
            );
        }
        "steps" => {
            if let Some(sc) = steps_ctrl {
                body = Some(build_number_popover(s, t, "STEPS", sc));
            }
        }
        "cfg" => {
            if let Some(cc) = cfg_ctrl {
                body = Some(build_number_popover(s, t, "CFG SCALE", cc));
            }
        }
        "seed" => {
            let seed_idx = match s.seed_mode {
                SeedMode::Random => 0,
                SeedMode::Fixed => 1,
                SeedMode::Increment => 2,
            };
            let seg = SegmentedControl::new(&["Random", "Fixed", "+1"], Some(seed_idx))
                .label("Seed mode")
                .width(None)
                .on_pick(|s: &mut StudioApp, idx, _| {
                    s.seed_mode = match idx {
                        0 => SeedMode::Random,
                        1 => SeedMode::Fixed,
                        _ => SeedMode::Increment,
                    };
                })
                .build(k);

            let mut seed_col = col()
                .w(260.0)
                .gap(8.0)
                .child(text("SEED").font(Type::PX_LABEL).color(t.p.muted))
                .child(seg);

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
                seed_col = seed_col.child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(field.grow(1.0))
                        .child(pixel_step_btn(t, "RND", move |s| {
                            let r = (scene_clock().now * 1_000_000.0) as i64 & 0x7fff_ffff;
                            s.chip_number_edit.replace_text(&r.to_string());
                            s.update_control_value(&nid_rnd, &key_rnd, json!(r));
                        })),
                );
            }

            body = Some(seed_col);
        }
        other if other.starts_with("pin:") => {
            let cid = &other["pin:".len()..];
            if let Some(ctrl) = all_controls.iter().find(|c| c.id == cid) {
                anchor_key = format!("chip-pin-{cid}");
                body = Some(match ctrl.kind {
                    ControlKind::Number => {
                        build_number_popover(s, t, &ctrl.label.to_ascii_uppercase(), ctrl)
                    }
                    ControlKind::Boolean => {
                        let flag = ctrl.value.as_bool().unwrap_or(false);
                        let nid = ctrl.node_id.clone();
                        let kn = ctrl.key.clone();
                        col()
                            .w(220.0)
                            .gap(8.0)
                            .child(
                                text(ctrl.label.to_ascii_uppercase())
                                    .font(Type::PX_LABEL)
                                    .color(t.p.muted),
                            )
                            .child(
                                row()
                                    .gap(8.0)
                                    .center_y()
                                    .child(pixel_switch_el(t, flag, &ctrl.label, move |s| {
                                        s.update_control_value(&nid, &kn, json!(!flag));
                                    }))
                                    .child(
                                        text(if flag { "ON" } else { "OFF" })
                                            .font(Type::PX)
                                            .color(t.p.ink),
                                    ),
                            )
                    }
                    ControlKind::Select => {
                        let nid = ctrl.node_id.clone();
                        let kn = ctrl.key.clone();
                        let cur = ctrl.value.as_str().unwrap_or("");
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
                                        .radius(4.0)
                                        .fill(if is_cur { t.p.coral_bg } else { t.p.panel })
                                        .border(
                                            1.0,
                                            if is_cur { t.p.coral } else { t.p.line },
                                        )
                                        .on_press(move |s: &mut StudioApp| {
                                            s.update_control_value(&n, &kname, json!(chosen));
                                            s.open_chip = None;
                                        })
                                        .child(
                                            text(name.to_string())
                                                .font(Type::SMALL)
                                                .color(t.p.ink),
                                        ),
                                );
                            }
                        }
                        col()
                            .w(240.0)
                            .gap(8.0)
                            .child(
                                text(ctrl.label.to_ascii_uppercase())
                                    .font(Type::PX_LABEL)
                                    .color(t.p.muted),
                            )
                            .child(
                                col()
                                    .max_h(200.0)
                                    .scroll(ScrollSpec { stick_bottom: false })
                                    .child(list),
                            )
                    }
                    _ => col()
                        .w(200.0)
                        .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink)),
                });
            }
        }
        _ => {}
    }

    if let Some(content) = body {
        popups.push(scrim("chip-popover-scrim", |s: &mut StudioApp| {
            s.open_chip = None;
        }));
        let card = t.framed(
            col()
                .key("chip-popover")
                .padding(12.0)
                .radius(6.0)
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

fn build_number_popover(s: &StudioApp, t: &StudioTheme, title: &str, ctrl: &Control) -> El {
    let k = &t.kit;
    let val = ctrl.value.as_f64().unwrap_or(0.0);
    let step = ctrl
        .step
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(
            if val.fract() == 0.0 && ctrl.key != "cfg" && ctrl.key != "denoise" {
                1.0
            } else {
                0.5
            },
        );
    let raw_min = ctrl.min.unwrap_or(0.0);
    let raw_max = ctrl.max.unwrap_or(if ctrl.key == "cfg" { 20.0 } else { 100.0 });
    let (min, max) = if raw_min.is_finite() && raw_max.is_finite() && raw_min < raw_max {
        (raw_min, raw_max)
    } else if raw_min.is_finite() && raw_max.is_finite() && raw_max < raw_min {
        (raw_max, raw_min)
    } else {
        (0.0, if ctrl.key == "cfg" { 20.0 } else { 100.0 })
    };
    let nid = ctrl.node_id.clone();
    let kn = ctrl.key.clone();

    let mut ticks = row().w_full().gap(3.0).center_y();
    const TICKS: usize = 12;
    let frac = if max > min {
        ((val - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let active_ticks = (frac * TICKS as f64).round() as usize;
    for i in 0..TICKS {
        let tick_val = min + (max - min) * (i as f64 + 1.0) / TICKS as f64;
        let rounded = if step >= 1.0 {
            json!(tick_val.round() as i64)
        } else {
            json!((tick_val * 2.0).round() / 2.0)
        };
        let n = nid.clone();
        let kname = kn.clone();
        let txt_sync = if step >= 1.0 {
            format!("{}", tick_val.round() as i64)
        } else {
            format_num((tick_val * 2.0).round() / 2.0)
        };
        ticks = ticks.child(
            el().role("button")
                .cursor(Cursor::Pointer)
                .grow(1.0)
                .h(12.0)
                .radius(1.0)
                .fill(if i < active_ticks { t.p.slider_fill } else { t.p.line })
                .on_press(move |s: &mut StudioApp| {
                    s.chip_number_edit.replace_text(&txt_sync);
                    s.update_control_value(&n, &kname, rounded.clone());
                }),
        );
    }

    let nid_sub = nid.clone();
    let kn_sub = kn.clone();
    let field = TextInput::new(&s.chip_number_edit)
        .width(Some(90.0))
        .on_edit(|s: &mut StudioApp| &mut s.chip_number_edit)
        .on_submit(move |s: &mut StudioApp, _| {
            if let Ok(parsed) = s.chip_number_edit.text.trim().parse::<f64>() {
                if !parsed.is_finite() {
                    return;
                }
                let clamped = parsed.clamp(min, max);
                let jv = if step >= 1.0 {
                    json!(clamped.round() as i64)
                } else {
                    json!((clamped * 100.0).round() / 100.0)
                };
                s.update_control_value(&nid_sub, &kn_sub, jv);
            }
        })
        .build(k);

    let nid_dec = nid.clone();
    let kn_dec = kn.clone();
    let nid_inc = nid;
    let kn_inc = kn;

    col()
        .w(240.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(title.to_string()).font(Type::PX_LABEL).color(t.p.muted))
                .child(spacer())
                .child(text(format_num(val)).font(Type::PX).color(t.p.ink)),
        )
        .child(ticks)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(pixel_step_btn(t, "\u{2212}", move |s| {
                    let next = (val - step).max(min);
                    let jv = if step >= 1.0 && next.fract() == 0.0 {
                        json!(next.round() as i64)
                    } else {
                        json!((next * 100.0).round() / 100.0)
                    };
                    s.chip_number_edit.replace_text(&format_num(next));
                    s.update_control_value(&nid_dec, &kn_dec, jv);
                }))
                .child(field.grow(1.0))
                .child(pixel_step_btn(t, "+", move |s| {
                    let next = (val + step).min(max);
                    let jv = if step >= 1.0 && next.fract() == 0.0 {
                        json!(next.round() as i64)
                    } else {
                        json!((next * 100.0).round() / 100.0)
                    };
                    s.chip_number_edit.replace_text(&format_num(next));
                    s.update_control_value(&nid_inc, &kn_inc, jv);
                })),
        )
}
