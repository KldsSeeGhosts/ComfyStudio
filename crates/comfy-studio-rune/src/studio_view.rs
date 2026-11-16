use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::StudioTheme;
use comfy_core::tags::{category_name, format_count};
use comfy_core::types::{Control, ControlGroup, ControlKind, OutputMode, SeedMode};
use comfy_core::workflows::{controls_for, is_lora_class, lora_choices};
use rune::{El, Key, ScrollSpec, SurfaceFit, col, el, icon, row, scene_clock, spacer, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Collapsible, ControlSize, IconButton,
    IconButtonVariant, SegmentedControl, Select, SelectAppearance, Switch, TextArea,
};
use serde_json::{Value, json};

pub fn build_studio_app_mode(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });

    // 1. Viewer header bar
    let selected_res = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().find(|r| &r.id == rid))
        .or_else(|| s.results.first());

    let viewer_meta = if is_running {
        "Live latent preview · Developing on GPU".to_string()
    } else if let Some(res) = selected_res {
        let dims = res
            .dimensions
            .map(|d| format!("{} × {}", d.width, d.height))
            .unwrap_or_else(|| "1024 × 1024".into());
        let dur = res
            .duration_secs
            .map(|d| format!(", {d:.1}s"))
            .unwrap_or_default();
        format!("{} · {dims}{dur}", res.workflow)
    } else {
        "No image selected".into()
    };

    let selected_fav = selected_res
        .map(|r| s.favorites.contains(&r.id))
        .unwrap_or(false);
    let selected_id_for_fav = selected_res.map(|r| r.id.clone());
    let selected_for_reuse = selected_res.cloned();

    let viewer_bar = row()
        .key("viewer-bar")
        .w_full()
        .h(34.0)
        .px(14.0)
        .center_y()
        .gap(8.0)
        .child(text(viewer_meta).font(k.ty.small).color(k.c.text_muted))
        .child(spacer())
        .child(
            Switch::new(s.live_preview)
                .label("Live preview")
                .on_toggle(|s: &mut StudioApp| s.live_preview = !s.live_preview)
                .build(k),
        )
        .child(
            Button::new("Reuse")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(selected_for_reuse.is_none())
                .on_press(move |s: &mut StudioApp| {
                    if let Some(ref r) = selected_for_reuse {
                        if let Some(wf) = s.active_workflow_mut() {
                            wf.prompt = r.prompt.clone();
                        }
                        let p = comfy_core::workflows::prompt_text(&r.prompt);
                        s.prompt_edit.replace_text(&p);
                    }
                })
                .build(k)
                .key("viewer-reuse"),
        )
        .child(
            IconButton::new(&icons::STAR)
                .variant(if selected_fav {
                    IconButtonVariant::Contrast
                } else {
                    IconButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Small)
                .label(if selected_fav { "Unfavorite" } else { "Favorite" })
                .on_press(move |s: &mut StudioApp| {
                    if let Some(ref id) = selected_id_for_fav {
                        if !s.favorites.remove(id) {
                            s.favorites.insert(id.clone());
                        }
                    }
                })
                .build(k)
                .key("viewer-favorite"),
        );

    // 2. Neutral image well (untinted surround for accurate color judgment)
    let active_img = if is_running {
        s.live_preview_image.as_ref().or_else(|| {
            selected_res.and_then(|r| s.result_images.get(&r.id))
        })
    } else {
        selected_res.and_then(|r| s.result_images.get(&r.id))
    };

    let well_stage = {
        let mut stage = col()
            .key("image-well")
            .w_full()
            .grow(1.0)
            .min_h(160.0)
            .mx(14.0)
            .radius(k.radius.lg)
            .fill(t.well)
            .border(1.0, if is_running { t.live.alpha(0.65) } else { t.well_border })
            .center()
            .padding(14.0);

        if let Some(img) = active_img {
            stage = stage.child(
                el().key("stage-artwork")
                    .w_full()
                    .h_full()
                    .radius(k.radius.md)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            stage = stage.child(
                col()
                    .center()
                    .gap(6.0)
                    .child(icon(&icons::SPARK, 24.0).color(k.c.text_faint))
                    .child(
                        text("Ready to generate")
                            .font(k.ty.body_medium)
                            .color(k.c.text_muted),
                    ),
            );
        }
        row().w_full().grow(1.0).min_h(0.0).child(stage)
    };

    // 3. Filmstrip of queued + session results
    let mut strip_row = row().gap(8.0).px(14.0).py(6.0).center_y();
    for job in &s.queue {
        strip_row = strip_row.child(
            col()
                .size(56.0, 56.0)
                .radius(k.radius.md)
                .fill(t.live_wash)
                .border(1.0, t.live)
                .center()
                .gap(2.0)
                .child(icon(&icons::SPARK, 14.0).color(t.live))
                .child(
                    text(if job.running { "Live" } else { "Wait" })
                        .font(k.ty.small_medium)
                        .color(t.live),
                ),
        );
    }
    for res in s.results.iter().take(16) {
        let rid = res.id.clone();
        let is_sel = s.selected_result_id.as_deref() == Some(res.id.as_str());
        let mut tile = el()
            .key(format!("filmstrip-{}", res.prompt_id))
            .role("button")
            .label(res.title.clone())
            .size(56.0, 56.0)
            .radius(k.radius.md)
            .fill(k.c.layer_02)
            .border(
                if is_sel { 1.5 } else { 0.5 },
                if is_sel { k.c.text_base } else { k.c.border_base },
            )
            .on_press(move |s: &mut StudioApp| s.selected_result_id = Some(rid.clone()));
        if let Some(img) = s.result_images.get(&res.id) {
            tile = tile.pixels_fit(img.pixels(), SurfaceFit::Fill);
        }
        strip_row = strip_row.child(tile);
    }
    let filmstrip = el().key("filmstrip").w_full().scroll_x().child(strip_row);

    // 4. Prompt Composer with Danbooru tag completion strip + Generate / Stop button
    let composer = build_prompt_composer(s, t, layer);

    col()
        .key("studio-app-mode")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .pb(12.0)
        .child(viewer_bar)
        .child(well_stage)
        .child(filmstrip)
        .child(composer)
}

fn build_prompt_composer(s: &StudioApp, t: &StudioTheme, _layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let suggestions = s.current_tag_suggestions();

    let mut box_col = col()
        .key("prompt-composer")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(14.0)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_base);

    // Inline Danbooru tag completion strip when typing a tag
    if !suggestions.is_empty() {
        let mut tag_row = row().w_full().gap(6.0).center_y().scroll_x();
        for (idx, sug) in suggestions.iter().enumerate() {
            let active = idx == s.tag_index.min(suggestions.len() - 1);
            let cat = category_name(sug.tag.category);
            let cnt = format_count(sug.tag.count);
            let label = format!("{} · {cnt}", sug.tag.name);
            tag_row = tag_row.child(
                row()
                    .key(format!("tag-sug-{idx}"))
                    .role("button")
                    .label(label.clone())
                    .h(24.0)
                    .px(8.0)
                    .gap(5.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .fill(if active { k.c.layer_03 } else { k.c.layer_02 })
                    .border(0.5, if active { k.c.border_strong } else { k.c.border_weak })
                    .on_press(move |s: &mut StudioApp| {
                        s.accept_tag_suggestion(idx);
                    })
                    .child(text(sug.tag.name.clone()).font(k.ty.small_medium).color(k.c.text_base))
                    .child(text(format!("{cat} {cnt}")).font(k.ty.small).color(k.c.text_faint)),
            );
        }
        box_col = box_col.child(tag_row);
    }

    let pos_area = TextArea::new(&s.prompt_edit)
        .label("Positive prompt")
        .placeholder("Describe the image, lighting, composition, or type Danbooru tags…")
        .width(None)
        .rows(2)
        .on_edit(|s: &mut StudioApp| &mut s.prompt_edit)
        .on_change(|s: &mut StudioApp, _| {
            s.tag_index = 0;
            s.sync_prompt_edits_to_workflow();
        })
        .on_key(|s: &mut StudioApp, ev, _| {
            if ev.key == Key::Tab {
                let sugs = s.current_tag_suggestions();
                if !sugs.is_empty() {
                    let idx = s.tag_index.min(sugs.len() - 1);
                    return s.accept_tag_suggestion(idx);
                }
            }
            if ev.is_command('\r') || (ev.key == Key::Enter && ev.mods.cmd) {
                s.generate(scene_clock().now);
                return true;
            }
            false
        })
        .build(k)
        .key("positive-prompt-field");

    box_col = box_col.child(pos_area);

    if s.show_negative {
        let neg_area = TextArea::new(&s.negative_edit)
            .label("Negative prompt")
            .placeholder("What to avoid (blurry, watermark, artifacts)…")
            .width(None)
            .rows(2)
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_change(|s: &mut StudioApp, _| s.sync_prompt_edits_to_workflow())
            .build(k)
            .key("negative-prompt-field");
        box_col = box_col.child(neg_area);
    }

    let action_btn = if is_running {
        row()
            .key("stop-button")
            .role("button")
            .label("Stop generation")
            .h(30.0)
            .px(14.0)
            .gap(6.0)
            .center()
            .radius(k.radius.md)
            .fill(t.live)
            .on_press(|s: &mut StudioApp| s.stop_runs())
            .child(icon(&icons::STOP, 12.0).color(rune::Color::WHITE))
            .child(
                text(if s.queue.len() > 1 {
                    format!("Stop (+{})", s.queue.len() - 1)
                } else {
                    "Stop".into()
                })
                .font(k.ty.ui_medium)
                .color(rune::Color::WHITE),
            )
    } else {
        Button::new(if s.demo_mode { "Simulate ⌘↵" } else { "Generate ⌘↵" })
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Regular)
            .on_press(|s: &mut StudioApp| s.generate(scene_clock().now))
            .build(k)
            .key("generate-button")
    };

    let bottom_row = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            Button::new(if s.show_negative {
                "Hide negative"
            } else {
                "Negative prompt"
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut StudioApp| s.show_negative = !s.show_negative)
            .build(k)
            .key("toggle-negative"),
        )
        .child(
            Switch::new(s.auto_queue)
                .label("Auto queue")
                .on_toggle(|s: &mut StudioApp| s.auto_queue = !s.auto_queue)
                .build(k),
        )
        .child(
            Button::new(format!("×{}", s.batch_runs))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut StudioApp| {
                    s.batch_runs = match s.batch_runs {
                        1 => 2,
                        2 => 4,
                        _ => 1,
                    };
                })
                .build(k)
                .key("batch-runs-cycle"),
        )
        .child(spacer())
        .child(action_btn);

    row().w_full().px(14.0).child(box_col.child(bottom_row))
}

pub fn build_inspector(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let Some(wf) = s.active_workflow() else {
        return col()
            .w_full()
            .padding(16.0)
            .child(text("No workflow open.").font(k.ty.ui).color(k.c.text_muted));
    };

    let controls = controls_for(&wf.prompt, &s.definitions);

    let model_controls: Vec<&Control> = controls
        .iter()
        .filter(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "vae_name" | "clip_name" | "model_name"))
        .collect();
    let size_controls: Vec<&Control> = controls
        .iter()
        .filter(|c| c.group == ControlGroup::Image)
        .collect();
    let sampling_controls: Vec<&Control> = controls
        .iter()
        .filter(|c| {
            c.group == ControlGroup::Sampling
                && !matches!(
                    c.key.as_str(),
                    "ckpt_name" | "unet_name" | "vae_name" | "clip_name" | "model_name" | "lora_name" | "strength_model" | "strength_clip"
                )
        })
        .collect();
    let pinned_controls: Vec<&Control> = controls
        .iter()
        .filter(|c| wf.pinned.contains(&c.id))
        .collect();

    // LoRA loader nodes in active workflow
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

    let available_loras = lora_choices(&s.definitions);

    let mut content = col().w_full().padding(14.0).gap(12.0);

    // Header
    content = content.child(
        row()
            .w_full()
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .child(text(wf.name.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                    .child(
                        text(format!("{} nodes · {} controls", wf.prompt.len(), controls.len()))
                            .font(k.ty.small)
                            .color(k.c.text_faint),
                    ),
            )
            .child(Badge::new(wf.source.label()).variant(BadgeVariant::Neutral).build(k)),
    );

    // 1. Model section
    if !model_controls.is_empty() {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        for ctrl in model_controls {
            body = body.child(render_control_row(s, t, ctrl, layer));
        }
        content = content.child(
            Collapsible::new("Model & Encoders", s.section_model_open)
                .on_toggle(|s: &mut StudioApp| s.section_model_open = !s.section_model_open)
                .child(body)
                .build(k)
                .key("insp-model"),
        );
    }

    // 2. LoRA stack section (with on/off bypass switch, strength steppers, Add LoRA)
    {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        if lora_nodes.is_empty() {
            body = body.child(
                text("No LoRAs in this workflow chain.")
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            );
        }
        for (nid, lora_name, strength, enabled) in lora_nodes {
            let nid_toggle = nid.clone();
            let nid_dec = nid.clone();
            let nid_inc = nid.clone();
            let nid_rm = nid.clone();
            let short_name = lora_name.strip_suffix(".safetensors").unwrap_or(&lora_name).to_string();

            body = body.child(
                col()
                    .w_full()
                    .padding(10.0)
                    .gap(8.0)
                    .radius(k.radius.md)
                    .fill(k.c.layer_01)
                    .border(0.5, k.c.border_weak)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(
                                Switch::new(enabled)
                                    .label(short_name)
                                    .on_toggle(move |s: &mut StudioApp| {
                                        s.toggle_node_bypass(&nid_toggle);
                                    })
                                    .build(k),
                            )
                            .child(spacer())
                            .child(
                                Button::new("Remove")
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Mini)
                                    .on_press(move |s: &mut StudioApp| {
                                        s.remove_lora_from_active(&nid_rm);
                                    })
                                    .build(k),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(text("Strength").font(k.ty.small).color(k.c.text_muted))
                            .child(spacer())
                            .child(
                                Button::new("−")
                                    .variant(ButtonVariant::Neutral)
                                    .control_size(ControlSize::Mini)
                                    .on_press(move |s: &mut StudioApp| {
                                        let next = ((strength - 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(&nid_dec, "strength_model", json!(next));
                                    })
                                    .build(k),
                            )
                            .child(
                                text(format!("{strength:.2}"))
                                    .font(k.ty.small_medium)
                                    .color(k.c.text_base),
                            )
                            .child(
                                Button::new("+")
                                    .variant(ButtonVariant::Neutral)
                                    .control_size(ControlSize::Mini)
                                    .on_press(move |s: &mut StudioApp| {
                                        let next = ((strength + 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(&nid_inc, "strength_model", json!(next));
                                    })
                                    .build(k),
                            ),
                    ),
            );
        }

        if let Some(first_lora) = available_loras.first().cloned() {
            body = body.child(
                Button::new("+ Add LoRA")
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut StudioApp| s.add_lora_to_active(&first_lora))
                    .build(k)
                    .key("insp-add-lora"),
            );
        }

        content = content.child(
            Collapsible::new("LoRAs", s.section_loras_open)
                .on_toggle(|s: &mut StudioApp| s.section_loras_open = !s.section_loras_open)
                .child(body)
                .build(k)
                .key("insp-loras"),
        );
    }

    // 3. Size & Batch section
    if !size_controls.is_empty() {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        // Quick aspect ratio presets
        body = body.child(
            row()
                .w_full()
                .gap(4.0)
                .child(aspect_preset_btn(k, "1:1", 1024, 1024))
                .child(aspect_preset_btn(k, "3:4", 896, 1152))
                .child(aspect_preset_btn(k, "4:3", 1152, 896))
                .child(aspect_preset_btn(k, "16:9", 1344, 768)),
        );
        for ctrl in size_controls {
            body = body.child(render_control_row(s, t, ctrl, layer));
        }
        content = content.child(
            Collapsible::new("Size & Batch", s.section_size_open)
                .on_toggle(|s: &mut StudioApp| s.section_size_open = !s.section_size_open)
                .child(body)
                .build(k)
                .key("insp-size"),
        );
    }

    // 4. Sampling & Seed Mode section
    {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        let seed_idx = match s.seed_mode {
            SeedMode::Random => 0,
            SeedMode::Fixed => 1,
            SeedMode::Increment => 2,
        };
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Seed behavior").font(k.ty.small).color(k.c.text_muted))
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
                ),
        );

        let out_idx = match s.output_mode {
            OutputMode::Workflow => 0,
            OutputMode::Save => 1,
            OutputMode::Preview => 2,
        };
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Image outputs").font(k.ty.small).color(k.c.text_muted))
                .child(
                    SegmentedControl::new(&["Workflow", "Save", "Temp"], Some(out_idx))
                        .label("Image output mode")
                        .width(None)
                        .on_pick(|s: &mut StudioApp, idx, _| {
                            s.output_mode = match idx {
                                0 => OutputMode::Workflow,
                                1 => OutputMode::Save,
                                _ => OutputMode::Preview,
                            };
                        })
                        .build(k),
                ),
        );

        for ctrl in sampling_controls {
            body = body.child(render_control_row(s, t, ctrl, layer));
        }

        content = content.child(
            Collapsible::new("Sampling & Output", s.section_sampling_open)
                .on_toggle(|s: &mut StudioApp| s.section_sampling_open = !s.section_sampling_open)
                .child(body)
                .build(k)
                .key("insp-sampling"),
        );
    }

    // 5. Pinned controls
    if !pinned_controls.is_empty() {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        for ctrl in pinned_controls {
            body = body.child(render_control_row(s, t, ctrl, layer));
        }
        content = content.child(
            Collapsible::new("Pinned Controls", s.section_pinned_open)
                .on_toggle(|s: &mut StudioApp| s.section_pinned_open = !s.section_pinned_open)
                .child(body)
                .build(k)
                .key("insp-pinned"),
        );
    }

    // 6. All Inputs section
    {
        let mut body = col().w_full().gap(8.0).pt(6.0);
        for ctrl in &controls {
            body = body.child(render_control_row(s, t, ctrl, layer));
        }
        content = content.child(
            Collapsible::new("All Inputs", s.section_all_open)
                .on_toggle(|s: &mut StudioApp| s.section_all_open = !s.section_all_open)
                .child(body)
                .build(k)
                .key("insp-all-inputs"),
        );
    }

    el().key("inspector-scroll")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(content)
}

fn aspect_preset_btn(k: &rune_kit::Kit, label: &str, w: i64, h: i64) -> El {
    Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Mini)
        .on_press(move |s: &mut StudioApp| {
            if let Some(wf) = s.active_workflow().cloned() {
                for (nid, node) in &wf.prompt {
                    if node.inputs.contains_key("width") && node.inputs.contains_key("height") {
                        s.update_control_value(nid, "width", json!(w));
                        s.update_control_value(nid, "height", json!(h));
                    }
                }
            }
        })
        .build(k)
}

pub fn render_control_row(
    s: &StudioApp,
    t: &StudioTheme,
    ctrl: &Control,
    layer: &mut Vec<El>,
) -> El {
    let k = &t.kit;
    let nid = ctrl.node_id.clone();
    let key_name = ctrl.key.clone();
    let select_key = format!("sel-{}", ctrl.id);

    let widget = match ctrl.kind {
        ControlKind::Select => {
            let opts: Vec<String> = ctrl
                .options
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .collect();
            let cur = ctrl.value.as_str();
            let sk_open = select_key.clone();
            let sk_choose = select_key.clone();
            Select::new(&select_key, &opts)
                .label(&ctrl.label)
                .appearance(SelectAppearance::Field)
                .width(168.0)
                .current(cur)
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
                    s.update_control_value(&nid, &key_name, json!(chosen));
                    if s.open_select.as_deref() == Some(sk_choose.as_str()) {
                        s.open_select = None;
                    }
                })
                .build(k, layer)
        }
        ControlKind::Boolean => {
            let flag = ctrl.value.as_bool().unwrap_or(false);
            Switch::new(flag)
                .label(&ctrl.label)
                .on_toggle(move |s: &mut StudioApp| {
                    s.update_control_value(&nid, &key_name, json!(!flag));
                })
                .build(k)
        }
        ControlKind::Number => {
            let val = ctrl.value.as_f64().unwrap_or(0.0);
            let step = ctrl.step.unwrap_or(if val.fract() == 0.0 && ctrl.key != "cfg" && ctrl.key != "denoise" {
                1.0
            } else {
                0.5
            });
            let min = ctrl.min;
            let max = ctrl.max;
            let nid_dec = nid.clone();
            let key_dec = key_name.clone();
            let nid_inc = nid.clone();
            let key_inc = key_name.clone();
            let formatted = if step >= 1.0 && val.fract() == 0.0 {
                format!("{}", val as i64)
            } else {
                format!("{val:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
            };

            row()
                .center_y()
                .gap(5.0)
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Mini)
                        .on_press(move |s: &mut StudioApp| {
                            let mut next = val - step;
                            if let Some(lo) = min {
                                next = next.max(lo);
                            }
                            let json_v = if step >= 1.0 && next.fract() == 0.0 {
                                json!(next.round() as i64)
                            } else {
                                json!((next * 100.0).round() / 100.0)
                            };
                            s.update_control_value(&nid_dec, &key_dec, json_v);
                        })
                        .build(k),
                )
                .child(
                    el().min_w(48.0)
                        .center()
                        .child(text(formatted).font(k.ty.small_medium).color(k.c.text_base)),
                )
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Mini)
                        .on_press(move |s: &mut StudioApp| {
                            let mut next = val + step;
                            if let Some(hi) = max {
                                next = next.min(hi);
                            }
                            let json_v = if step >= 1.0 && next.fract() == 0.0 {
                                json!(next.round() as i64)
                            } else {
                                json!((next * 100.0).round() / 100.0)
                            };
                            s.update_control_value(&nid_inc, &key_inc, json_v);
                        })
                        .build(k),
                )
        }
        _ => {
            let txt = ctrl
                .value
                .as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| ctrl.value.to_string());
            let short: String = txt.chars().take(22).collect();
            text(short).font(k.ty.small).color(k.c.text_muted)
        }
    };

    let is_pinned = s
        .active_workflow()
        .map(|w| w.pinned.contains(&ctrl.id))
        .unwrap_or(false);
    let cid_pin = ctrl.id.clone();

    row()
        .key(format!("ctrl-{}", ctrl.id))
        .w_full()
        .py(4.0)
        .center_y()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(ctrl.label.clone()).font(k.ty.small_medium).color(k.c.text_base))
                .child(
                    text(format!("{} #{}", ctrl.node_title, ctrl.node_id))
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                ),
        )
        .child(widget)
        .child(
            IconButton::new(&icons::STAR)
                .variant(if is_pinned {
                    IconButtonVariant::Contrast
                } else {
                    IconButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Small)
                .label(if is_pinned { "Unpin control" } else { "Pin control" })
                .on_press(move |s: &mut StudioApp| s.toggle_pin(&cid_pin))
                .build(k),
        )
}
