use crate::icons;
use crate::state::{EnvironmentSnapshot, ManagerSection, StudioApp};
use crate::theme::StudioTheme;
use comfy_core::types::{ConnectionState, ServiceState};
use rune::{El, ScrollSpec, col, el, icon, row, spacer, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, SegmentedControl, Switch, TextInput,
};

pub fn build_manager_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let sec_idx = match s.manager_section {
        ManagerSection::Extensions => 0,
        ManagerSection::Models => 1,
        ManagerSection::Snapshots => 2,
        ManagerSection::Terminal => 3,
    };

    let top = row()
        .key("manager-topbar")
        .w_full()
        .px(18.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
        .child(
            SegmentedControl::new(
                &["Custom Nodes", "Model Library", "Snapshots", "Server Logs"],
                Some(sec_idx),
            )
            .label("Manager section")
            .width(Some(496.0))
            .on_pick(|s: &mut StudioApp, idx, _| {
                s.manager_section = match idx {
                    0 => ManagerSection::Extensions,
                    1 => ManagerSection::Models,
                    2 => ManagerSection::Snapshots,
                    _ => ManagerSection::Terminal,
                };
            })
            .build(k)
            .key("manager-tabs"),
        )
        .child(spacer())
        .child(Badge::new("ComfyUI-Manager V4").variant(BadgeVariant::Neutral).build(k));

    let content = match s.manager_section {
        ManagerSection::Extensions => build_extensions_tab(s, t),
        ManagerSection::Models => build_models_tab(s, t),
        ManagerSection::Snapshots => build_snapshots_tab(s, t),
        ManagerSection::Terminal => build_terminal_tab(s, t),
    };

    col()
        .key("manager-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(top)
        .child(
            el().key("manager-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(content),
        )
}

fn build_extensions_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut list = col().w_full().padding(18.0).gap(10.0);

    for (idx, pack) in s.extension_packs.iter().enumerate() {
        let mut status_badges = row().center_y().gap(6.0);
        status_badges = status_badges.child(
            Badge::new(format!("v{}", pack.version))
                .variant(BadgeVariant::Neutral)
                .build(k),
        );
        if pack.update_available {
            status_badges = status_badges.child(
                Badge::new("Update available")
                    .variant(BadgeVariant::Accent)
                    .build(k),
            );
        }

        let action_btn = if pack.update_available {
            Button::new("Update")
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.update_available = false;
                        s.server_logs.push(format!("[Manager] Updated {} to latest.", p.name));
                    }
                })
                .build(k)
        } else if pack.installed {
            Button::new("Installed")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.installed = false;
                    }
                })
                .build(k)
        } else {
            Button::new("Install")
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.installed = true;
                        s.server_logs.push(format!("[Manager] Queued install for {}.", p.name));
                    }
                })
                .build(k)
        };

        list = list.child(
            row()
                .key(format!("ext-{}", pack.id))
                .w_full()
                .padding(14.0)
                .gap(12.0)
                .center_y()
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .border(0.5, k.c.border_base)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .center_y()
                                .gap(8.0)
                                .child(text(pack.name).font(k.ty.body_medium).color(k.c.text_base))
                                .child(text(format!("by {}", pack.author)).font(k.ty.small).color(k.c.text_faint))
                                .child(status_badges),
                        )
                        .child(text(pack.summary).font(k.ty.small).color(k.c.text_muted)),
                )
                .child(action_btn),
        );
    }
    list
}

fn build_models_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.model_search.text.trim().to_ascii_lowercase();

    let mut folder_pills = row().gap(6.0).center_y();
    for folder in &s.model_folders {
        let f_clone = folder.clone();
        let active = &s.active_model_folder == folder;
        folder_pills = folder_pills.child(
            Button::new(folder.as_str())
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut StudioApp| {
                    s.active_model_folder = f_clone.clone();
                    if s.demo_mode {
                        s.model_files = match f_clone.as_str() {
                            "loras" => vec![
                                "ink_wash_lighting.safetensors".into(),
                                "kodak_vision3_grain.safetensors".into(),
                                "architectural_detail_v2.safetensors".into(),
                            ],
                            "vae" => vec!["sdxl_vae_fp16fix.safetensors".into()],
                            _ => vec![
                                "sd_xl_base_1.0.safetensors".into(),
                                "anima_xl_v4.safetensors".into(),
                                "flux1_dev_fp8.safetensors".into(),
                            ],
                        };
                    }
                })
                .build(k),
        );
    }

    let body = col()
        .w_full()
        .padding(18.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(folder_pills)
                .child(spacer())
                .child(
                    TextInput::new(&s.model_search)
                        .leading_icon(&icons::SEARCH)
                        .placeholder("Filter server models…")
                        .width(Some(240.0))
                        .on_edit(|s: &mut StudioApp| &mut s.model_search)
                        .build(k),
                ),
        );

    let mut card = col()
        .w_full()
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_base);

    for (i, file) in s
        .model_files
        .iter()
        .filter(|m| query.is_empty() || m.to_ascii_lowercase().contains(&query))
        .enumerate()
    {
        if i > 0 {
            card = card.child(el().w_full().h(0.5).fill(k.c.border_weak));
        }
        let ext = file.rsplit('.').next().unwrap_or("bin").to_ascii_uppercase();
        card = card.child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .center_y()
                .gap(10.0)
                .child(Badge::new(ext).variant(BadgeVariant::Neutral).build(k))
                .child(text(file.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                .child(spacer())
                .child(
                    text(format!("models/{}", s.active_model_folder))
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                ),
        );
    }
    body.child(card)
}

fn build_snapshots_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut col_out = col()
        .w_full()
        .padding(18.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .child(
                            text("Environment Snapshots & Rollback")
                                .font(k.ty.body_medium)
                                .color(k.c.text_base),
                        )
                        .child(
                            text("Capture pinned ComfyUI + custom node revisions before upgrading.")
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    Button::new("+ Create Snapshot")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut StudioApp| {
                            let n = s.snapshots.len() + 1;
                            s.snapshots.insert(
                                0,
                                EnvironmentSnapshot {
                                    id: format!("snap-custom-{n}"),
                                    label: format!("Manual checkpoint #{n}"),
                                    created: "Just now".into(),
                                    comfy_version: "0.45.0".into(),
                                    node_packs: s.extension_packs.iter().filter(|p| p.installed).count(),
                                    active: false,
                                },
                            );
                        })
                        .build(k)
                        .key("create-snapshot"),
                ),
        );

    for (idx, snap) in s.snapshots.iter().enumerate() {
        col_out = col_out.child(
            row()
                .w_full()
                .padding(14.0)
                .gap(12.0)
                .center_y()
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .border(0.5, k.c.border_base)
                .child(
                    col()
                        .grow(1.0)
                        .gap(3.0)
                        .child(
                            row()
                                .center_y()
                                .gap(8.0)
                                .child(text(snap.label.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                                .child(if snap.active {
                                    Badge::new("Active").variant(BadgeVariant::Accent).build(k)
                                } else {
                                    Badge::new("Saved").variant(BadgeVariant::Subtle).build(k)
                                }),
                        )
                        .child(
                            text(format!(
                                "[{}] {} · ComfyUI {} · {} node packs",
                                snap.id, snap.created, snap.comfy_version, snap.node_packs
                            ))
                            .font(k.ty.small)
                            .color(k.c.text_muted),
                        ),
                )
                .child(
                    Button::new(if snap.active { "Current" } else { "Restore" })
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .disabled(snap.active)
                        .on_press(move |s: &mut StudioApp| {
                            for (i, item) in s.snapshots.iter_mut().enumerate() {
                                item.active = i == idx;
                            }
                            s.server_logs.push(
                                "[Snapshot] Staged restore-snapshot.json for next ComfyUI restart.".into(),
                            );
                        })
                        .build(k),
                ),
        );
    }
    col_out
}

fn build_terminal_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut term = col()
        .w_full()
        .padding(14.0)
        .gap(5.0)
        .radius(k.radius.lg)
        .fill(t.well)
        .border(0.5, t.well_border);

    for line in &s.server_logs {
        term = term.child(
            text(line.clone())
                .font(k.ty.mono)
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection()),
        );
    }

    col()
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(icon(&icons::TERMINAL, 16.0).color(k.c.text_muted))
                .child(
                    text("  ComfyUI Server Output (Read-only diagnostic stream)")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                ),
        )
        .child(term)
}

pub fn build_server_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let conn_label = if s.demo_mode {
        "Demo workspace (simulated GPU, no network traffic)"
    } else {
        match s.connection {
            ConnectionState::Connected => "Connected to ComfyUI API & WebSocket",
            ConnectionState::Connecting => "Connecting…",
            ConnectionState::Denied => "Authentication denied",
            ConnectionState::Disconnected => "Offline",
        }
    };

    let svc_label = match s.service_state {
        ServiceState::Active => "Running (systemd active)",
        ServiceState::Inactive => "Stopped",
        ServiceState::Activating => "Starting…",
        ServiceState::Deactivating => "Stopping…",
        ServiceState::Failed => "Failed",
        ServiceState::Error => "SSH unreachable",
        ServiceState::Unset | ServiceState::Unknown => "Unchecked",
    };

    // Connection group
    let conn_card = col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_base)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("Connection Profile").font(k.ty.body_medium).color(k.c.text_base))
                .child(spacer())
                .child(
                    Switch::new(s.demo_mode)
                        .label("Demo workspace")
                        .on_toggle(|s: &mut StudioApp| {
                            s.demo_mode = !s.demo_mode;
                            if s.demo_mode {
                                s.connection = ConnectionState::Connected;
                            }
                        })
                        .build(k),
                ),
        )
        .child(labeled_input(k, "Profile name", &s.profile_name_edit, |s| &mut s.profile_name_edit))
        .child(labeled_input(k, "ComfyUI URL", &s.profile_url_edit, |s| &mut s.profile_url_edit))
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(conn_label).font(k.ty.small).color(k.c.text_muted))
                .child(spacer())
                .child(
                    Button::new("Save & Connect")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut StudioApp| s.connect_live_server())
                        .build(k)
                        .key("server-connect-btn"),
                ),
        );

    // Service & Startup Args Builder (Comfy Desktop parity)
    let mut args_row = row().gap(6.0).center_y();
    for flag in [
        "--preview-method auto",
        "--enable-manager",
        "--highvram",
        "--lowvram",
        "--bf16-unet",
    ] {
        let f_owned = flag.to_string();
        let enabled = s.profile.launch_args.iter().any(|a| flag.contains(a.as_str()));
        args_row = args_row.child(
            Button::new(flag)
                .variant(if enabled {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .control_size(ControlSize::Mini)
                .on_press(move |s: &mut StudioApp| {
                    let first = f_owned.split_whitespace().next().unwrap_or("").to_string();
                    if s.profile.launch_args.contains(&first) {
                        s.profile.launch_args.retain(|x| x != &first);
                    } else {
                        s.profile.launch_args.push(first);
                    }
                })
                .build(k),
        );
    }

    let service_card = col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_base)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("ComfyUI Service & Launch Arguments").font(k.ty.body_medium).color(k.c.text_base))
                .child(spacer())
                .child(Badge::new(svc_label).variant(BadgeVariant::Neutral).build(k)),
        )
        .child(labeled_input(k, "SSH host", &s.profile_ssh_edit, |s| &mut s.profile_ssh_edit))
        .child(labeled_input(k, "Systemd unit", &s.profile_service_edit, |s| &mut s.profile_service_edit))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Launch argument presets").font(k.ty.small).color(k.c.text_muted))
                .child(args_row),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    Button::new("Start")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut StudioApp| s.trigger_service_action("start"))
                        .build(k),
                )
                .child(
                    Button::new("Restart")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut StudioApp| s.trigger_service_action("restart"))
                        .build(k),
                )
                .child(
                    Button::new("Stop")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut StudioApp| s.trigger_service_action("stop"))
                        .build(k),
                ),
        );

    // Hardware telemetry
    let hw_card = if let Some(stats) = &s.stats {
        let dev = stats.devices.first();
        let gpu_name = dev.map(|d| d.name.as_str()).unwrap_or("Unknown GPU");
        let (used_gb, tot_gb, ratio) = if let Some(d) = dev {
            let u = d.vram_total.saturating_sub(d.vram_free) as f64 / (1u64 << 30) as f64;
            let tot = d.vram_total.max(1) as f64 / (1u64 << 30) as f64;
            (u, tot, (u / tot).clamp(0.0, 1.0) as f32)
        } else {
            (0.0, 0.0, 0.0)
        };
        col()
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(0.5, k.c.border_base)
            .child(text("Hardware & Runtime Telemetry").font(k.ty.body_medium).color(k.c.text_base))
            .child(fact_row(k, "GPU Device", gpu_name))
            .child(fact_row(k, "VRAM Usage", &format!("{used_gb:.1} GB / {tot_gb:.1} GB")))
            .child(
                el().w_full()
                    .h(6.0)
                    .radius(3.0)
                    .fill(k.c.layer_03)
                    .child(el().w(420.0 * ratio).h(6.0).radius(3.0).fill(t.ok)),
            )
            .child(fact_row(k, "ComfyUI Version", &stats.system.comfyui_version))
            .child(fact_row(k, "Python Runtime", &stats.system.python_version))
            .child(fact_row(k, "Registered Node Types", &format!("{}", s.definitions.len())))
    } else {
        col().w_full()
    };

    let page_body = col()
        .w_full()
        .max_w(760.0)
        .padding(20.0)
        .gap(14.0)
        .child(conn_card)
        .child(service_card)
        .child(hw_card);

    el().key("server-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(page_body)
}

fn labeled_input(
    k: &rune_kit::Kit,
    label: &str,
    edit: &rune::TextEdit,
    access: fn(&mut StudioApp) -> &mut rune::TextEdit,
) -> El {
    row()
        .w_full()
        .center_y()
        .gap(12.0)
        .child(
            el().w(140.0)
                .child(text(label.to_string()).font(k.ty.small_medium).color(k.c.text_muted)),
        )
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(
                    TextInput::new(edit)
                        .label(label)
                        .width(None)
                        .on_edit(access)
                        .build(k),
                ),
        )
}

fn fact_row(k: &rune_kit::Kit, label: &str, value: &str) -> El {
    row()
        .w_full()
        .center_y()
        .child(text(label.to_string()).font(k.ty.small).color(k.c.text_muted))
        .child(spacer())
        .child(text(value.to_string()).font(k.ty.small_medium).color(k.c.text_base))
}
