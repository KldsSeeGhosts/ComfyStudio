use crate::icons;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{Control, ControlGroup, ControlKind, OutputMode, SeedMode};
use comfy_core::workflows::{is_lora_class, lora_choices};
use rune::{Cursor, El, Key, col, el, icon, row, spacer, text};
use rune_kit::{Select, SelectAppearance};
use serde_json::{Value, json};

pub const TUNE_DRAWER_WIDTH: f32 = 360.0;

/// The controls drawer: the workflow's generation settings in a few short groups, sliding
/// over the Studio's trailing edge. Returns `None` while it is closed, so the layer only
/// carries it when the TUNE chip or the inspector toggle opened it.
pub fn build_tune_drawer(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> Option<El> {
    if !s.tune_drawer_is_visible() {
        return None;
    }

    let Some(wf) = s.active_workflow() else {
        let body = col()
            .w_full()
            .padding(14.0)
            .child(text("No workflow open.").font(Type::SMALL).color(t.p.faint));
        return Some(drawer_frame(t, "Comfy Studio", body));
    };

    let name = wf.name.clone();
    let body = tune_sections(s, t, layer, true);
    Some(drawer_frame(t, &name, body))
}

/// The Tune drawer sections as a plain column (brief 3.3): the panel's All controls
/// disclosure shows these inline instead of asking for the drawer. With
/// `inline_menus` a Select builds its menu into `layer` beside its field (the
/// drawer, rebuilt every frame). Without it only the field renders, and the
/// host builds the open menu itself (the panel, whose body is memoised: a
/// memo hit runs no builder, so a menu pushed to `layer` from inside would
/// vanish on the next idle frame).
pub fn tune_sections(
    s: &StudioApp,
    t: &StudioTheme,
    layer: &mut Vec<El>,
    inline_menus: bool,
) -> El {
    let k = &t.kit;
    // Only the docked Create panel builds its menus outside (it memoises its
    // body), so `inline_menus` false is the docked host. The panel edits the
    // model file, LoRAs, width and height above this list, so the docked
    // groups leave those out; the filter and Show advanced still list them.
    let docked = !inline_menus;
    let Some(wf) = s.active_workflow() else {
        return col()
            .w_full()
            .padding(14.0)
            .child(text("No workflow open.").font(Type::SMALL).color(t.p.faint));
    };
    let slot = s.capabilities(wf).source_slot;
    let cached = s.controls(wf);
    let controls: Vec<_> = cached
        .iter()
        .filter(|c| {
            s.source.is_none()
                || slot
                    .as_ref()
                    .is_none_or(|s| s.key != c.key || s.node_id != c.node_id)
        })
        .collect();
    let model_controls: Vec<&Control> = controls
        .iter()
        .copied()
        .filter(|c| in_model_group(c, docked))
        .collect();
    let size_controls: Vec<&Control> = controls
        .iter()
        .copied()
        .filter(|c| in_size_group(c, docked))
        .collect();
    let sampling_controls: Vec<&Control> = controls
        .iter()
        .copied()
        .filter(|c| {
            c.group == ControlGroup::Sampling
                && !matches!(
                    c.key.as_str(),
                    "ckpt_name"
                        | "unet_name"
                        | "vae_name"
                        | "clip_name"
                        | "model_name"
                        | "lora_name"
                        | "strength_model"
                        | "strength_clip"
                )
        })
        .collect();
    // Pinned inputs that the groups above already show would only repeat them.
    let shown: Vec<&str> = model_controls
        .iter()
        .chain(&size_controls)
        .chain(&sampling_controls)
        .map(|c| c.id.as_str())
        .collect();
    let pinned_controls: Vec<&Control> = controls
        .iter()
        .copied()
        .filter(|c| wf.pinned.contains(&c.id) && !shown.contains(&c.id.as_str()))
        .collect();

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

    let mut body = if docked {
        col().w_full().pt(6.0).gap(10.0)
    } else {
        col().w_full().padding(14.0).gap(10.0)
    };

    // Filter parameters (SwarmUI): typing narrows the panel to matching inputs from every node.
    let filter_input = rune::text_input(&s.controls_filter, Type::SMALL)
        .w_full()
        .color(t.p.ink)
        .placeholder("Filter parameters", t.p.faint)
        .caret(t.p.accent_text, k.selection())
        .on_edit(|s: &mut StudioApp| &mut s.controls_filter)
        .on_input_key(crate::composer::field_escape)
        .label("Filter parameters")
        .key("controls-filter");
    let mut filter_row = row()
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.p.canvas)
        .border(
            if s.controls_filter.focused { 2.0 } else { 1.0 },
            if s.controls_filter.focused {
                t.p.accent_text
            } else {
                t.p.line_strong
            },
        )
        .child(icon(&icons::SEARCH, 12.0).color(t.p.faint))
        .child(el().grow(1.0).min_w(0.0).child(filter_input));
    let query = s.controls_filter.text.trim().to_lowercase();
    if !query.is_empty() {
        filter_row = filter_row.child(
            el().role("button")
                .label("Clear filter")
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.controls_filter.replace_text(""))
                .child(icon(&icons::CLOSE, 11.0).color(t.p.muted)),
        );
    }
    body = body.child(filter_row);
    if let Some(source) = s
        .source
        .as_ref()
        .and_then(|id| s.results.iter().find(|r| &r.id == id))
        && slot.is_some()
    {
        body = body.child(
            row()
                .center_y()
                .gap(8.)
                .child(
                    crate::compare::media(s, source, t, rune::SurfaceFit::Fill)
                        .size(32., 32.)
                        .clip_rounded(8.),
                )
                .child(
                    col()
                        .min_w(0.)
                        .child(ui::section_label("Source take", t))
                        .child(
                            text(source.asset.filename.clone())
                                .font(Type::SMALL)
                                .color(t.p.muted)
                                .truncate(),
                        ),
                ),
        );
    }

    if !query.is_empty() {
        let matches: Vec<&Control> = controls
            .iter()
            .copied()
            .filter(|c| {
                c.label.to_lowercase().contains(&query)
                    || c.key.to_lowercase().contains(&query)
                    || c.node_title.to_lowercase().contains(&query)
            })
            .collect();
        if matches.is_empty() {
            body = body.child(
                text("No inputs match this filter.")
                    .font(Type::SMALL)
                    .color(t.p.faint),
            );
        }
        for ctrl in matches {
            body = body.child(render_tune_row(
                s,
                t,
                ctrl,
                wf.pinned.contains(&ctrl.id),
                true,
                layer,
                inline_menus,
            ));
        }
        return body;
    }

    // MODEL
    if !model_controls.is_empty() {
        body = body.child(drawer_section_header(
            t,
            "Model",
            s.section_model_open,
            |s: &mut StudioApp| s.section_model_open = !s.section_model_open,
        ));
        if s.section_model_open {
            for ctrl in model_controls {
                body = body.child(render_tune_row(
                    s,
                    t,
                    ctrl,
                    wf.pinned.contains(&ctrl.id),
                    false,
                    layer,
                    inline_menus,
                ));
            }
        }
    }

    // LORAS: the docked panel shows them as cards above.
    if !docked {
    body = body.child(drawer_section_header(
        t,
        "LoRAs",
        s.section_loras_open,
        |s: &mut StudioApp| s.section_loras_open = !s.section_loras_open,
    ));
    if s.section_loras_open && lora_nodes.is_empty() {
        body = body.child(
            text("No LoRAs in this workflow.")
                .font(Type::SMALL)
                .color(t.p.faint),
        );
    }
    if s.section_loras_open {
        for (nid, lora_name, strength, enabled) in lora_nodes {
            let nid_t = nid.clone();
            let nid_d = nid.clone();
            let nid_i = nid.clone();
            let nid_r = nid.clone();
            let short = shorten_model_name(&lora_name);
            body = body.child(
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
                            .child(
                                ui::switch(enabled, false, t, move |s: &mut StudioApp| {
                                    s.toggle_lora(&nid_t);
                                })
                                .label(short.clone()),
                            )
                            .child(text(short).font(Type::SMALL).color(t.p.ink))
                            .child(spacer())
                            .child(
                                el().role("button")
                                    .label("Remove LoRA")
                                    .cursor(Cursor::Pointer)
                                    .on_press(move |s: &mut StudioApp| {
                                        s.remove_lora_from_active(&nid_r)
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
                            .child(number_field(
                                s,
                                t,
                                &format!("lora-{nid_d}"),
                                &nid_d,
                                "strength_model",
                                strength,
                                Some(-4.0),
                                Some(4.0),
                                false,
                                64.0,
                            )),
                    )
                    .child(control_slider(
                        t,
                        &format!("lora-{nid_i}"),
                        strength,
                        -2.0,
                        2.0,
                        0.05,
                        nid_i.clone(),
                        "strength_model".into(),
                    )),
            );
        }
        if let Some(first_lora) = available_loras.first().cloned() {
            body = body.child(
                t.outlined(
                    row()
                        .role("button")
                        .label("Add LoRA")
                        .cursor(Cursor::Pointer)
                        .h(26.0)
                        .px(10.0)
                        .radius(4.0)
                        .fill(t.p.canvas)
                        .center()
                        .gap(5.0)
                        .on_press(move |s: &mut StudioApp| s.add_lora_to_active(&first_lora))
                        .child(icon(&icons::PLUS, 12.0).color(t.p.ink))
                        .child(text("Add LoRA").font(Type::SMALL).color(t.p.ink)),
                ),
            );
        }
    }
    }

    // SIZE
    if !size_controls.is_empty() {
        body = body.child(drawer_section_header(
            t,
            "Size",
            s.section_size_open,
            |s: &mut StudioApp| s.section_size_open = !s.section_size_open,
        ));
        if s.section_size_open {
            for ctrl in size_controls {
                body = body.child(render_tune_row(
                    s,
                    t,
                    ctrl,
                    wf.pinned.contains(&ctrl.id),
                    false,
                    layer,
                    inline_menus,
                ));
            }
        }
    }

    // SAMPLING
    body = body.child(drawer_section_header(
        t,
        "Sampling",
        s.section_sampling_open,
        |s: &mut StudioApp| s.section_sampling_open = !s.section_sampling_open,
    ));
    // Docked, the panel's Seed cell names the mode and opens Advanced, where the mode
    // and the value are edited; the list keeps each pass's seed value but not a second
    // mode switch.
    let panel_has_seed =
        docked && cached.iter().any(|c| matches!(c.key.as_str(), "seed" | "noise_seed"));
    if s.section_sampling_open {
        let seed_idx = match s.seed_mode {
            SeedMode::Random => 0,
            SeedMode::Fixed => 1,
            SeedMode::Increment => 2,
        };
        if !panel_has_seed {
            body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Seed mode").font(Type::SMALL).color(t.p.ink))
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
                    .label("Seed behavior"),
                ),
            );
        }
        // Docked, a graph with several sampling passes lists each pass under
        // its name, so two Steps rows always say which pass they set.
        let owned: Vec<Control> = cached.to_vec();
        let passes = if docked {
            crate::composer::sampling_passes(&wf.prompt, &owned)
        } else {
            Vec::new()
        };
        if passes.len() >= 2 {
            for (i, node) in passes.iter().enumerate() {
                body = body.child(
                    row()
                        .key(format!("controls-pass-{node}"))
                        .w_full()
                        .pt(4.0)
                        .child(
                            text(crate::composer::pass_name(i))
                                .font(Type::LABEL)
                                .color(t.p.muted),
                        ),
                );
                for ctrl in sampling_controls.iter().filter(|c| &c.node_id == node) {
                    body = body.child(render_tune_row(
                        s,
                        t,
                        ctrl,
                        wf.pinned.contains(&ctrl.id),
                        false,
                        layer,
                        inline_menus,
                    ));
                }
            }
        }
        let rest = sampling_controls
            .iter()
            .filter(|c| passes.len() < 2 || !passes.contains(&c.node_id));
        if passes.len() >= 2 && rest.clone().next().is_some() {
            body = body.child(
                row().w_full().pt(4.0).child(
                    text("Other sampling inputs")
                        .font(Type::LABEL)
                        .color(t.p.muted),
                ),
            );
        }
        for ctrl in rest {
            body = body.child(render_tune_row(
                s,
                t,
                ctrl,
                wf.pinned.contains(&ctrl.id),
                false,
                layer,
                inline_menus,
            ));
        }
    }

    // OUTPUT
    body = body.child(drawer_section_label(t, "Output"));
    let out_idx = match s.output_mode {
        OutputMode::Workflow => 0,
        OutputMode::Save => 1,
        OutputMode::Preview => 2,
    };
    body = body
        .child(
            ui::segmented(
                &["Workflow", "Save", "Temp"],
                out_idx,
                t,
                |s: &mut StudioApp, idx| {
                    s.output_mode = match idx {
                        0 => OutputMode::Workflow,
                        1 => OutputMode::Save,
                        _ => OutputMode::Preview,
                    };
                },
            )
            .label("Image output mode"),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text("Live preview").font(Type::SMALL).color(t.p.ink))
                .child(spacer())
                .child(
                    ui::switch(s.live_preview, false, t, |s: &mut StudioApp| {
                        s.live_preview = !s.live_preview;
                    })
                    .label("Live preview"),
                ),
        );

    // PINNED: controls the user chose to keep in view, from ALL INPUTS.
    if !pinned_controls.is_empty() {
        body = body.child(drawer_section_header(
            t,
            "Pinned",
            s.section_pinned_open,
            |s: &mut StudioApp| s.section_pinned_open = !s.section_pinned_open,
        ));
        if s.section_pinned_open {
            for ctrl in pinned_controls {
                body = body.child(render_tune_row(s, t, ctrl, true, false, layer, inline_menus));
            }
        }
    }

    // Every other input stays behind one switch at the bottom, as SwarmUI's "Display
    // advanced options" does, with a count of what it hides. Only the row carries the
    // press handler; the switch inside is a mirror of the state, or one tap would toggle
    // the flag twice.
    let all_open = s.section_all_open;
    body = body.child(
        row()
            .key("controls-all-inputs")
            .role("button")
            .label(if all_open {
                "Hide advanced inputs"
            } else {
                "Show advanced inputs"
            })
            .cursor(Cursor::Pointer)
            .w_full()
            .mt(6.0)
            .px(8.0)
            .h(30.0)
            .gap(8.0)
            .center_y()
            .radius(StudioTheme::R_SM)
            .fill(t.p.hover)
            .on_press(|s: &mut StudioApp| s.section_all_open = !s.section_all_open)
            .child(
                ui::switch(all_open, true, t, |_: &mut StudioApp| {}).label("Show advanced inputs"),
            )
            .child(text("Show advanced").font(Type::SMALL).color(t.p.ink))
            .child(spacer())
            .child(
                text(if docked {
                    format!("{} inputs", controls.len())
                } else {
                    format!("{} INPUTS", controls.len())
                })
                    .font(Type::SMALL)
                    .color(t.p.faint),
            ),
    );
    if all_open {
        body = body.child(drawer_section_label(t, "Advanced"));
        for ctrl in &controls {
            body = body.child(render_tune_row(
                s,
                t,
                ctrl,
                wf.pinned.contains(&ctrl.id),
                true,
                layer,
                inline_menus,
            ));
        }
    }

    body
}



/// Whether a control sits in the Model group. Docked, the main model file is
/// left out: the panel's model row edits it. VAE and text encoder stay.
fn in_model_group(c: &Control, docked: bool) -> bool {
    match c.key.as_str() {
        "vae_name" | "clip_name" => true,
        "ckpt_name" | "unet_name" | "model_name" => !docked,
        _ => false,
    }
}

/// Whether a control sits in the Size group. Docked, width and height are left
/// out: the panel's aspect track and resolution edit them.
fn in_size_group(c: &Control, docked: bool) -> bool {
    c.group == ControlGroup::Image && !(docked && matches!(c.key.as_str(), "width" | "height"))
}

/// The drawer panel, pinned to the window's trailing edge below the title strip.
fn drawer_frame(t: &StudioTheme, title: &str, body: El) -> El {
    let header = row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .center_y()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Controls").font(Type::SECTION).color(t.p.faint))
                .child(text(title.to_string()).font(Type::HEADING).color(t.p.ink)),
        )
        .child(
            el().key("controls-panel-hide")
                .role("button")
                .label("Hide controls")
                .cursor(Cursor::Pointer)
                .size(28.0, 28.0)
                .radius(8.0)
                .hover(t.p.ink.alpha(0.06))
                .center()
                .on_press(|s: &mut StudioApp| {
                    s.tune_drawer_open = false;
                    s.open_select = None;
                    s.inspector.set_open(false);
                })
                .child(icon(&icons::SIDEBAR, 14.0).color(t.p.muted)),
        );

    let panel = col()
        .key("controls-panel")
        .w(TUNE_DRAWER_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(t.p.floating)
        .box_shadow(t.large_shadow())
        .child(header)
        .child(crate::ui::scroll_viewport("inspector-scroll", body));

    el().key("tune-drawer")
        .pin(
            None,
            Some(crate::theme::titlebar_height()),
            Some(0.0),
            Some(0.0),
        )
        .w(TUNE_DRAWER_WIDTH)
        .child(panel.pin(None, Some(0.0), Some(0.0), Some(0.0)))
}

/// A collapsible group header: a quiet Inter label with a chevron, toggling the matching
/// `section_*_open` flag on press.
fn drawer_section_header(
    t: &StudioTheme,
    label: &str,
    open: bool,
    on_toggle: impl Fn(&mut StudioApp) + 'static,
) -> El {
    row()
        .role("button")
        .label(format!("{label} section"))
        .cursor(Cursor::Pointer)
        .w_full()
        .gap(6.0)
        .center_y()
        .pt(6.0)
        .radius(8.0)
        .hover(t.p.ink.alpha(0.05))
        .on_press(on_toggle)
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.0,
            )
            .color(t.p.faint),
        )
        .child(ui::section_label(label, t))
}

/// A plain Inter group header for sections that do not collapse.
fn drawer_section_label(t: &StudioTheme, label: &str) -> El {
    row().w_full().pt(6.0).child(ui::section_label(label, t))
}

/// The configured Select for one tune control, shared by the inline row and
/// by `tune_open_menu`, so field and menu always agree.
fn tune_select(s: &StudioApp, ctrl: &Control) -> Select {
    let nid = ctrl.node_id.clone();
    let key_name = ctrl.key.clone();
    let select_key = format!("tune-sel-{}", ctrl.id);
    let opts: Vec<String> = ctrl
        .options
        .iter()
        .map(|v| {
            v.as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| v.to_string())
        })
        .collect();
    // Model files show their short names. The menu maps a chosen label back to the
    // full file name; when two short names collide, the full names show instead.
    let is_model = matches!(ctrl.key.as_str(), "ckpt_name" | "unet_name" | "model_name");
    let labels: Vec<String> = if is_model {
        let short: Vec<String> = opts.iter().map(|o| shorten_model_name(o)).collect();
        let unique = short
            .iter()
            .enumerate()
            .all(|(i, v)| !short[..i].contains(v));
        if unique { short } else { opts.clone() }
    } else {
        opts.clone()
    };
    let cur = ctrl
        .options
        .iter()
        .position(|v| v == &ctrl.value)
        .map(|i| labels[i].clone())
        .or_else(|| ctrl.value.as_str().map(ToOwned::to_owned));
    let options = ctrl.options.clone();
    let shown = labels.clone();
    let sk_open = select_key.clone();
    let sk_choose = select_key.clone();
    Select::new(&select_key, &shown)
        .label(&ctrl.label)
        .appearance(SelectAppearance::Field)
        .width(152.0)
        .current(cur.as_deref())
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
}

/// Whether `tune_sections` would draw this control's row right now: the
/// filter match, or any open section that lists it (its group, Pinned, or
/// Advanced). The panel builds an open menu only for a drawn field, whose
/// trigger anchors it.
fn tune_ctrl_visible(s: &StudioApp, ctrl: &Control) -> bool {
    let query = s.controls_filter.text.trim().to_lowercase();
    if !query.is_empty() {
        return ctrl.label.to_lowercase().contains(&query)
            || ctrl.key.to_lowercase().contains(&query)
            || ctrl.node_title.to_lowercase().contains(&query);
    }
    // Only the docked panel asks, so its docked groups apply.
    let in_model = in_model_group(ctrl, true);
    let in_size = in_size_group(ctrl, true);
    let in_sampling = ctrl.group == ControlGroup::Sampling
        && !matches!(
            ctrl.key.as_str(),
            "ckpt_name"
                | "unet_name"
                | "vae_name"
                | "clip_name"
                | "model_name"
                | "lora_name"
                | "strength_model"
                | "strength_clip"
        );
    let grouped = (in_model && s.section_model_open)
        || (in_size && s.section_size_open)
        || (in_sampling && s.section_sampling_open);
    let pinned = s
        .active_workflow()
        .is_some_and(|wf| wf.pinned.contains(&ctrl.id))
        && !(in_model || in_size || in_sampling)
        && s.section_pinned_open;
    grouped || pinned || s.section_all_open
}

/// Build the open tune Select's menu into `layer`, for a host that memoises
/// its body (the Create panel). The field rides in the cached body; this
/// runs every frame the panel draws, so a memo hit never drops the menu.
pub fn tune_open_menu(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> bool {
    let Some(ctrl_id) = s
        .open_select
        .as_deref()
        .and_then(|k| k.strip_prefix("tune-sel-"))
    else {
        return false;
    };
    let Some(wf) = s.active_workflow() else {
        return false;
    };
    let controls = s.controls(wf);
    let Some(ctrl) = controls.iter().find(|c| c.id == ctrl_id).cloned() else {
        return false;
    };
    if !uses_tune_select(&ctrl) || !tune_ctrl_visible(s, &ctrl) {
        return false;
    }
    let _ = tune_select(s, &ctrl).build(&t.kit, layer);
    true
}

// The feed supplies the primary image. Additional references, such as a
// Role-Ref pose guide, use the server's existing LoadImage file list.
fn uses_tune_select(ctrl: &Control) -> bool {
    ctrl.kind == ControlKind::Select
        || (ctrl.kind == ControlKind::Image && !ctrl.options.is_empty())
}

fn render_tune_row(
    s: &StudioApp,
    t: &StudioTheme,
    ctrl: &Control,
    is_pinned: bool,
    show_node: bool,
    layer: &mut Vec<El>,
    inline_menus: bool,
) -> El {
    let k = &t.kit;
    let nid = ctrl.node_id.clone();
    let key_name = ctrl.key.clone();

    let widget = match ctrl.kind {
        _ if uses_tune_select(ctrl) => {
            let select = tune_select(s, ctrl);
            if inline_menus {
                select.build(k, layer)
            } else {
                // The panel memoises its body; its open menu is built outside
                // the memo per frame (see `tune_open_menu`).
                select.trigger(k)
            }
        }
        ControlKind::Boolean => {
            let flag = ctrl.value.as_bool().unwrap_or(false);
            ui::switch(flag, false, t, move |s: &mut StudioApp| {
                s.update_control_value(&nid, &key_name, json!(!flag));
            })
            .label(ctrl.label.clone())
        }
        ControlKind::Number => {
            let val = ctrl.value.as_f64().unwrap_or(0.0);
            let step = ctrl.step.unwrap_or(match ctrl.key.as_str() {
                "width" | "height" => 64.0,
                "denoise" | "strength_model" | "strength_clip" => 0.05,
                "cfg" => 0.5,
                _ if val.fract() == 0.0 => 1.0,
                _ => 0.5,
            });
            let min = ctrl.min;
            let max = ctrl.max;

            // A bounded number gets SwarmUI's layout: the value on the label line and a
            // full-width slider under it. Seeds and unbounded inputs keep the stepper.
            if let Some((lo, hi)) = slider_range(ctrl) {
                let slider = control_slider(
                    t,
                    &ctrl.id,
                    val,
                    lo,
                    hi,
                    step,
                    nid.clone(),
                    key_name.clone(),
                );
                return col()
                    .key(format!("ctrl-{}", ctrl.id))
                    .w_full()
                    .py(3.0)
                    .gap(4.0)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(control_label(t, ctrl, show_node))
                            .child(number_field(
                                s,
                                t,
                                &ctrl.id,
                                &nid,
                                &key_name,
                                val,
                                ctrl.min.or(Some(lo)),
                                ctrl.max,
                                step >= 1.0 && val.fract() == 0.0,
                                72.0,
                            )),
                    )
                    .child(slider);
            }

            let integer = step >= 1.0 && val.fract() == 0.0;
            let mut field_row = row().center_y().gap(4.0).child(number_field(
                s,
                t,
                &ctrl.id,
                &nid,
                &key_name,
                val,
                min,
                max,
                integer,
                if matches!(ctrl.key.as_str(), "seed" | "noise_seed") {
                    132.0
                } else {
                    88.0
                },
            ));
            if matches!(ctrl.key.as_str(), "seed" | "noise_seed") {
                // A new random seed, and Fixed so it is the one the next run uses.
                let (nid_r, kn_r) = (nid.clone(), key_name.clone());
                field_row = field_row.child(
                    el().key(format!("seed-dice-{}", ctrl.id))
                        .role("button")
                        .label("Random seed")
                        .cursor(Cursor::Pointer)
                        .size(26.0, 26.0)
                        .center()
                        .radius(4.0)
                        .border(1.0, t.p.line_strong)
                        .hover(t.p.accent_bg)
                        .on_press(move |s: &mut StudioApp| {
                            let seed = rand_seed();
                            s.update_control_value(&nid_r, &kn_r, json!(seed));
                            s.seed_mode = SeedMode::Fixed;
                        })
                        .child(icon(&icons::RELOAD, 12.0).color(t.p.muted)),
                );
            }
            field_row
        }
        _ => {
            let s_val = ctrl
                .value
                .as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| ctrl.value.to_string());
            text(s_val).font(Type::SMALL).color(t.p.muted)
        }
    };
    let hovered = s.hovered_tune_ctrl.as_deref() == Some(ctrl.id.as_str());
    let cid_hover = ctrl.id.clone();
    let cid_pin = ctrl.id.clone();

    let pin_el = if is_pinned || hovered {
        el().role("button")
            .label(if is_pinned {
                "Unpin control"
            } else {
                "Pin control"
            })
            .cursor(Cursor::Pointer)
            .size(22.0, 22.0)
            .radius(4.0)
            .center()
            .on_press(move |s: &mut StudioApp| s.toggle_pin(&cid_pin))
            .child(
                icon(
                    if is_pinned {
                        &icons::PIN_ON
                    } else {
                        &icons::PIN
                    },
                    12.0,
                )
                .color(if is_pinned {
                    t.p.accent_text
                } else {
                    t.p.muted
                }),
            )
    } else {
        el().size(22.0, 22.0)
    };

    row()
        .w_full()
        .py(3.0)
        .center_y()
        .gap(6.0)
        .on_hover_change(move |s: &mut StudioApp, h, _| {
            if h {
                s.hovered_tune_ctrl = Some(cid_hover.clone());
            } else if s.hovered_tune_ctrl.as_deref() == Some(cid_hover.as_str()) {
                s.hovered_tune_ctrl = None;
            }
        })
        .child(control_label(t, ctrl, show_node))
        .child(widget)
        .child(pin_el)
}

/// A fresh seed for the dice button.
fn rand_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    // xorshift, so two quick presses don't give neighbouring seeds
    let mut x = n ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x % 1_000_000_000_000_000
}

/// A control's name, with the node it belongs to underneath only where several nodes can
/// share a name (the advanced list).
fn control_label(t: &StudioTheme, ctrl: &Control, show_node: bool) -> El {
    let mut c = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink));
    if show_node {
        c = c.child(
            text(ctrl.node_title.clone())
                .font(Type::SMALL)
                .color(t.p.faint),
        );
    }
    c
}

/// The range a slider can cover, or `None` when the input should keep a stepper: seeds, and
/// numbers without bounds or with a range too wide to drag through.
fn slider_range(ctrl: &Control) -> Option<(f64, f64)> {
    if matches!(ctrl.key.as_str(), "seed" | "noise_seed") {
        return None;
    }
    // Without the server's node definitions (offline, or a node that doesn't publish
    // bounds) the common inputs still get the ranges people actually use.
    let fallback = match ctrl.key.as_str() {
        "width" | "height" => Some((256.0, 2048.0)),
        "steps" => Some((1.0, 100.0)),
        "cfg" => Some((1.0, 20.0)),
        "denoise" => Some((0.0, 1.0)),
        "batch_size" => Some((1.0, 16.0)),
        "strength_model" | "strength_clip" => Some((-2.0, 2.0)),
        _ => None,
    };
    let (lo, hi) = match (ctrl.min, ctrl.max) {
        (Some(lo), Some(hi)) => (lo, hi),
        _ => fallback?,
    };
    let hi = match ctrl.key.as_str() {
        // ComfyUI allows 16384 px and 10000 steps; nobody drags there.
        "width" | "height" => hi.min(2048.0),
        "steps" => hi.min(100.0),
        "cfg" => hi.min(20.0),
        "batch_size" => hi.min(16.0),
        _ => hi,
    };
    (hi > lo && hi - lo <= 4096.0).then_some((lo, hi))
}

/// A number you can type into: shows the value; a click selects it for typing, Enter or a
/// click elsewhere applies it (clamped to the input's bounds), Escape cancels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn number_field(
    s: &StudioApp,
    t: &StudioTheme,
    id: &str,
    node_id: &str,
    key: &str,
    val: f64,
    min: Option<f64>,
    max: Option<f64>,
    integer: bool,
    width: f32,
) -> El {
    let editing = s.number_target.as_ref().is_some_and(|n| n.id == id);
    let shell = row()
        .key(format!("num-{id}"))
        .w(width)
        .h(26.0)
        .px(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.p.canvas);
    if editing {
        let input = rune::text_input(&s.number_edit, Type::NUM_LG)
            .w_full()
            .color(t.p.ink)
            .caret(t.p.accent_text, t.kit.selection())
            .on_edit(|s: &mut StudioApp| &mut s.number_edit)
            .on_input_key(|s: &mut StudioApp, ev, tx| match ev.key {
                Key::Enter | Key::Tab => {
                    s.commit_number_edit();
                    true
                }
                Key::Escape => {
                    s.cancel_number_edit();
                    tx.blur();
                    true
                }
                _ => false,
            })
            .key(format!("num-input-{id}"));
        return shell.border(2.0, t.p.accent_text).child(input);
    }
    let target = crate::state::NumberTarget {
        id: id.to_string(),
        node_id: node_id.to_string(),
        key: key.to_string(),
        min,
        max,
        integer,
    };
    let shown = if integer {
        format!("{}", val.round() as i64)
    } else {
        format_num(val)
    };
    let current = shown.clone();
    shell
        .role("textbox")
        .label(format!("{key} {shown}"))
        .cursor(Cursor::Text)
        .border(1.0, t.p.line_strong)
        .hover(t.p.raised)
        .on_press(move |s: &mut StudioApp, tx: &mut rune::Tx| {
            s.begin_number_edit(target.clone(), &current);
            tx.focus(format!("num-input-{}", target.id), false);
        })
        .child(spacer())
        .child(text(shown).font(Type::NUM_LG).color(t.p.ink))
}

fn number_json(v: f64, step: f64) -> Value {
    if step >= 1.0 && v.fract() == 0.0 {
        json!(v.round() as i64)
    } else {
        json!((v * 100.0).round() / 100.0)
    }
}

/// A pixel slider: a 4 px track, coral up to the value, and a square thumb. Press or drag
/// anywhere on it to set the value, snapped to `step`.
#[allow(clippy::too_many_arguments)]
fn control_slider(
    t: &StudioTheme,
    id: &str,
    val: f64,
    lo: f64,
    hi: f64,
    step: f64,
    nid: String,
    key: String,
) -> El {
    ui::slider(&key, val, lo, hi, step, t, {
        let key = key.clone();
        move |s: &mut StudioApp, v| s.update_control_value(&nid, &key, number_json(v, step))
    })
    .key(format!("slider-{id}"))
}

// Shared small widgets. The composer's chip popovers use these too, so they stay pub(crate).

pub(crate) fn shorten_model_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let stripped = base
        .strip_suffix(".safetensors")
        .or_else(|| base.strip_suffix(".ckpt"))
        .or_else(|| base.strip_suffix(".pt"))
        .unwrap_or(base);
    if stripped.chars().count() > 22 {
        let short: String = stripped.chars().take(20).collect();
        format!("{short}\u{2026}")
    } else {
        stripped.to_string()
    }
}

pub(crate) fn format_num(val: f64) -> String {
    if val.fract() == 0.0 {
        format!("{}", val as i64)
    } else {
        format!("{val:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

pub(crate) fn step_button(
    t: &StudioTheme,
    label: &str,
    on_click: impl Fn(&mut StudioApp) + 'static,
) -> El {
    row()
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .fill(t.p.canvas)
        .border(1.0, t.p.line_strong)
        .on_press(on_click)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.ink))
}

pub(crate) fn labeled_switch(
    t: &StudioTheme,
    on: bool,
    label: &str,
    on_toggle: impl Fn(&mut StudioApp) + 'static,
) -> El {
    ui::switch(on, false, t, on_toggle).label(label.to_string())
}
