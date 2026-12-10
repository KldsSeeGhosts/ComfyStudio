use crate::icons;
use crate::state::{EnvironmentSnapshot, ManagerSection, StudioApp, WorkerMessage};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::client::{WINDOWS_COMFYUI_SERVICE, is_managed_windows_service};
use comfy_core::types::{ConnectionState, ServiceState};
use rune::{Color, Cursor, El, ScrollSpec, col, el, icon, row, spacer, text};
use rune_kit::TextInput;
use serde_json::Value;

pub fn build_server_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let windows = is_managed_windows_service(&s.profile_service_edit.text);
    let service_busy = s.windows_service_busy();
    let (conn_label, conn_tone) = if s.demo_mode {
        ("Demo", ui::BadgeTone::Warn)
    } else {
        match s.connection {
            ConnectionState::Connected => ("Connected", ui::BadgeTone::Ok),
            ConnectionState::Connecting => ("Connecting", ui::BadgeTone::Warn),
            ConnectionState::Denied => ("Auth denied", ui::BadgeTone::Danger),
            ConnectionState::Disconnected => ("Offline", ui::BadgeTone::Danger),
        }
    };

    let (svc_label, svc_tone) = match s.service_state {
        ServiceState::Active => ("Running", ui::BadgeTone::Ok),
        ServiceState::Inactive => ("Stopped", ui::BadgeTone::Neutral),
        ServiceState::Activating => ("Starting", ui::BadgeTone::Warn),
        ServiceState::Deactivating => ("Stopping", ui::BadgeTone::Warn),
        ServiceState::Failed => ("Failed", ui::BadgeTone::Danger),
        ServiceState::Error if windows => ("Action failed", ui::BadgeTone::Danger),
        ServiceState::Error => ("Unreachable", ui::BadgeTone::Danger),
        ServiceState::Unset | ServiceState::Unknown => ("Unchecked", ui::BadgeTone::Neutral),
    };

    // Server profile selector: one chip per saved profile, add and remove buttons.
    let mut profile_row = row().w_full().center_y().gap(6.0);
    for (idx, prof) in s.server_profiles.iter().enumerate() {
        let name = if prof.name.trim().is_empty() {
            format!("PROFILE {}", idx + 1)
        } else {
            prof.name.trim().to_string()
        };
        profile_row = profile_row.child(
            ui::chip(
                &name,
                "",
                idx == s.active_profile,
                false,
                false,
                t,
                move |s: &mut StudioApp| s.switch_server_profile(idx),
            )
            .key(format!("profile-chip-{idx}")),
        );
    }
    profile_row = profile_row.child(
        ui::icon_button(
            &icons::PLUS,
            "Add server profile",
            false,
            false,
            t,
            |s: &mut StudioApp| {
                let n = s.server_profiles.len() + 1;
                s.add_server_profile(crate::settings::ServerProfile {
                    name: format!("Server {n}"),
                    ..Default::default()
                });
            },
        )
        .key("profile-add-btn"),
    );
    if s.server_profiles.len() > 1 {
        let remove_idx = s.active_profile;
        profile_row = profile_row.child(
            ui::icon_button(
                &icons::CLOSE,
                "Remove active profile",
                false,
                false,
                t,
                move |s: &mut StudioApp| s.remove_server_profile(remove_idx),
            )
            .key("profile-remove-btn"),
        );
    }

    // Connection form card
    let conn_card = col()
        .grow(1.25)
        .min_w(0.0)
        .gap(10.0)
        .child(ui::section_label("Connection", t))
        .child(
            t.outlined(
                col()
                    .w_full()
                    .padding(18.0)
                    .gap(10.0)
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .child(text("Server profile").font(Type::HEADING).color(t.p.ink))
                            .child(spacer())
                            .child(ui::badge(conn_label, conn_tone, t)),
                    )
                    .child(profile_row)
                    .child(labeled_input(
                        k,
                        t,
                        "Name",
                        "My ComfyUI server",
                        &s.profile_name_edit,
                        |s| &mut s.profile_name_edit,
                    ))
                    .child(labeled_input(
                        k,
                        t,
                        "URL",
                        "http://127.0.0.1:8188",
                        &s.profile_url_edit,
                        |s| &mut s.profile_url_edit,
                    ))
                    .child(labeled_input(
                        k,
                        t,
                        "SSH host",
                        "Host alias or local",
                        &s.profile_ssh_edit,
                        |s| &mut s.profile_ssh_edit,
                    ))
                    .child(labeled_input(
                        k,
                        t,
                        "Service",
                        &format!("comfyui.service, {WINDOWS_COMFYUI_SERVICE}, or .bat path"),
                        &s.profile_service_edit,
                        |s| &mut s.profile_service_edit,
                    ))
                    .child(
                        row().w_full().pt(4.0).center_y().child(spacer()).child(
                            ui::button(
                                "Connect",
                                ui::ButtonVariant::Primary,
                                ui::ButtonSize::Md,
                                false,
                                t,
                                |s: &mut StudioApp| s.connect_live_server(),
                            )
                            .key("server-connect-btn"),
                        ),
                    ),
            ),
        );

    // Service + Demo switch column
    let service_col = col()
        .grow(0.85)
        .min_w(0.0)
        .gap(10.0)
        .child(ui::section_label("Service", t))
        .child(
            t.outlined(
                col()
                    .w_full()
                    .padding(18.0)
                    .gap(12.0)
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .child(text("ComfyUI service").font(Type::HEADING).color(t.p.ink))
                            .child(spacer())
                            .child(ui::badge(svc_label, svc_tone, t)),
                    )
                    .child(
                        text(if windows {
                            "Windows controller. Stop and Restart require an empty queue."
                        } else {
                            "Use a systemd unit, a local launcher, or windows-comfyui for a managed Windows host."
                        })
                        .font(Type::SMALL)
                        .color(t.p.muted)
                        .wrap(),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(ui::button(
                                "Start",
                                ui::ButtonVariant::Primary,
                                ui::ButtonSize::Sm,
                                service_busy,
                                t,
                                |s: &mut StudioApp| s.trigger_service_action("start"),
                            ))
                            .child(ui::button(
                                "Restart",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Sm,
                                service_busy,
                                t,
                                |s: &mut StudioApp| s.trigger_service_action("restart"),
                            ))
                            .child(ui::button(
                                "Stop",
                                ui::ButtonVariant::Danger,
                                ui::ButtonSize::Sm,
                                service_busy,
                                t,
                                |s: &mut StudioApp| s.trigger_service_action("stop"),
                            )),
                    )
                    .child(
                        row().w_full().child(
                            ui::button(
                                "Check status",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Sm,
                                service_busy,
                                t,
                                |s: &mut StudioApp| s.trigger_service_action("status"),
                            )
                            .key("server-service-status-btn"),
                        ),
                    )
                    .child(if let Some(message) = &s.service_message {
                        text(message.clone())
                            .font(Type::SMALL)
                            .color(t.p.danger)
                            .wrap()
                    } else {
                        el()
                    }),
            ),
        )
        .child(
            t.outlined(
                row()
                    .w_full()
                    .padding(14.0)
                    .gap(10.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        ui::switch(s.demo_mode, false, t, |s: &mut StudioApp| {
                            if s.demo_mode {
                                s.leave_demo();
                            } else {
                                s.enter_demo();
                            }
                            s.save_settings();
                        })
                        .key("server-demo-switch"),
                    )
                    .child(text("Use demo workspace").font(Type::LABEL).color(t.p.ink)),
            ),
        );

    // SYSTEM card (GPU, VRAM as pixel blocks, versions)
    let system_section = if let Some(stats) = &s.stats {
        let dev = stats.devices.first();
        let gpu_name = dev.map_or_else(
            || "Unknown GPU".to_string(),
            |d| crate::shell_ui::device_name(&d.name),
        );
        let (used_gb, tot_gb, ratio) = if let Some(d) = dev {
            let u = d.vram_total.saturating_sub(d.vram_free) as f64 / (1u64 << 30) as f64;
            let tot = d.vram_total.max(1) as f64 / (1u64 << 30) as f64;
            (u, tot, (u / tot).clamp(0.0, 1.0) as f32)
        } else {
            (0.0, 0.0, 0.0)
        };

        const TOTAL_BLOCKS: usize = 24;
        let filled_blocks = ((ratio * TOTAL_BLOCKS as f32).round() as usize).min(TOTAL_BLOCKS);
        let fill_color = if ratio > 0.85 {
            t.p.danger
        } else if ratio > 0.65 {
            t.p.warn
        } else {
            t.p.ok
        };
        let mut vram_blocks = row().gap(3.0).center_y();
        for idx in 0..TOTAL_BLOCKS {
            let filled = idx < filled_blocks;
            vram_blocks = vram_blocks.child(
                el().size(12.0, 14.0)
                    .radius(2.0)
                    .fill(if filled { fill_color } else { t.p.hover })
                    .border(1.0, if filled { fill_color.alpha(0.0) } else { t.p.line }),
            );
        }

        col()
            .w_full()
            .gap(10.0)
            .child(ui::section_label("System", t))
            .child(
                t.outlined(
                    col()
                        .w_full()
                        .padding(18.0)
                        .gap(12.0)
                        .radius(6.0)
                        .fill(t.p.raised)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .child(
                                    text(gpu_name.to_string())
                                        .font(Type::HEADING)
                                        .color(t.p.ink),
                                )
                                .child(spacer())
                                .child(ui::badge(
                                    &format!("{used_gb:.1} / {tot_gb:.1} GB VRAM"),
                                    ui::BadgeTone::Ok,
                                    t,
                                )),
                        )
                        .child(vram_blocks)
                        .child(match &s.node_list_problem {
                            Some(problem) => row()
                                .key("server-node-list-problem")
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(icon(&icons::ALERT, 14.0).color(t.p.warn))
                                .child(text(problem.clone()).font(Type::SMALL).color(t.p.warn).wrap()),
                            None => el(),
                        })
                        .child(el().w_full().h(1.0).fill(t.p.line))
                        .child(
                            row()
                                .w_full()
                                .gap(24.0)
                                .child(version_fact("ComfyUI", &stats.system.comfyui_version, t))
                                .child(version_fact("Python", &stats.system.python_version, t))
                                .child(version_fact(
                                    "Node types",
                                    &format!("{}", s.definitions.len()),
                                    t,
                                )),
                        ),
                ),
            )
    } else {
        col().w_full()
    };

    // The state of the connection at a glance, over a band of drifting dots that
    // only moves while the server is reachable.
    let live = s.demo_mode || s.connection == ConnectionState::Connected;
    let summary = s.stats.as_ref().map(|stats| {
        let mut parts = vec![format!("ComfyUI {}", stats.system.comfyui_version)];
        if let Some(d) = stats.devices.first() {
            parts.push(crate::shell_ui::device_name(&d.name));
        }
        parts.push(format!("{} node types", s.definitions.len()));
        parts.join(" · ")
    });
    let hero = el()
        .key("server-hero")
        .w_full()
        .h(128.0)
        .radius(StudioTheme::R_LG)
        .clip_rounded(StudioTheme::R_LG)
        .fill(t.p.raised)
        .border(1.0, t.p.line)
        .child(if live {
            el().absolute(0.0, -156.0).w_full().opacity(0.55).child(crate::dither::field(s, t))
        } else {
            el()
        })
        .child(
            row().absolute(0.0, 0.0).w_full().h_full().px(28.0).center_y().child(
            col()
                .gap(6.0)
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(el().size(10.0, 10.0).radius(5.0).fill(match conn_tone {
                            ui::BadgeTone::Ok => t.p.ok,
                            ui::BadgeTone::Danger => t.p.danger,
                            _ => t.p.warn,
                        }))
                        .child(text(conn_label).font(Type::TITLE).color(t.p.ink)),
                )
                .child(
                    text(summary.unwrap_or_else(|| s.profile.url.clone()))
                        .font(Type::BODY)
                        .color(t.p.muted),
                ),
            ),
        );

    let page_header = row()
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(text("Server").font(Type::TITLE).color(t.p.ink))
        .child(spacer())
        .child(
            text(s.profile.url.clone())
                .font(Type::SMALL)
                .color(t.p.muted),
        );

    // Local logs card: tails the local launcher's comfyui-studio.log.
    let logs_card = col()
        .w_full()
        .gap(10.0)
        .child(ui::section_label("Local logs", t))
        .child(ui::card_surface(
            t,
            col()
                .w_full()
                .padding(16.0)
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text("Local launcher output")
                                .font(Type::HEADING)
                                .color(t.p.ink),
                        )
                        .child(spacer())
                        .child(
                            ui::button(
                                "Refresh logs",
                                ui::ButtonVariant::Secondary,
                                ui::ButtonSize::Sm,
                                false,
                                t,
                                |s: &mut StudioApp| s.refresh_local_logs(),
                            )
                            .key("server-refresh-logs"),
                        ),
                )
                .child(if s.local_log_lines.is_empty() {
                    el().child(
                        text("No log lines yet. Refresh to tail the local launcher's log.")
                            .font(Type::SMALL)
                            .color(t.p.muted),
                    )
                } else {
                    let mut term = col()
                        .w_full()
                        .padding(12.0)
                        .gap(4.0)
                        .radius(4.0)
                        .fill(t.p.well);
                    for line in &s.local_log_lines {
                        term = term.child(
                            text(line.clone())
                                .font(Type::SMALL)
                                .color(t.p.ink)
                                .selectable(true)
                                .selection_color(k.selection()),
                        );
                    }
                    el().child(term)
                }),
        ));

    let page_body = col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(18.0)
        .child(hero)
        .child(row().w_full().gap(16.0).child(conn_card).child(service_col))
        .child(system_section)
        .child(build_launch_args_card(s, t))
        .child(logs_card);

    col()
        .key("server-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(page_header)
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(page_body),
        )
}

pub fn build_manager_page(s: &StudioApp, t: &StudioTheme) -> El {
    if !s.demo_mode {
        let top = row()
            .key("manager-topbar")
            .w_full()
            .px(24.0)
            .pt(20.0)
            .pb(14.0)
            .gap(12.0)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
            .child(text("Models").font(Type::TITLE).color(t.p.ink))
            .child(spacer());

        let content = col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(18.0)
            .child(build_models_tab(s, t));

        return col()
            .key("manager-page")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(t.p.canvas)
            .child(top)
            .child(
                el().key("manager-scroll")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(content),
            );
    }

    let sec_idx = match s.manager_section {
        ManagerSection::Extensions => 0,
        ManagerSection::Models => 1,
        ManagerSection::Snapshots => 2,
        ManagerSection::Terminal => 3,
    };

    let top = row()
        .key("manager-topbar")
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(text("Models & manager").font(Type::TITLE).color(t.p.ink))
        .child(ui::badge("Demo", ui::BadgeTone::Warn, t))
        .child(spacer())
        .child(
            ui::segmented(
                &["Custom nodes", "Model library", "Snapshots", "Server logs"],
                sec_idx,
                t,
                |s: &mut StudioApp, idx| {
                    s.manager_section = match idx {
                        0 => ManagerSection::Extensions,
                        1 => ManagerSection::Models,
                        2 => ManagerSection::Snapshots,
                        _ => ManagerSection::Terminal,
                    };
                },
            )
            .label("Manager section")
            .w(460.)
            .key("manager-tabs"),
        );

    let content = match s.manager_section {
        ManagerSection::Extensions => build_extensions_tab(s, t),
        ManagerSection::Models => col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(18.0)
            .child(build_models_tab(s, t)),
        ManagerSection::Snapshots => build_snapshots_tab(s, t),
        ManagerSection::Terminal => build_terminal_tab(s, t),
    };

    col()
        .key("manager-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(top)
        .child(
            el().key("manager-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        )
}

fn build_extensions_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let mut list = col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(12.0)
        .child(ui::section_label("Custom nodes", t));

    for (idx, pack) in s.extension_packs.iter().enumerate() {
        let mut status_badges = row().center_y().gap(6.0);
        status_badges = status_badges.child(ui::badge(
            &format!("V{}", pack.version),
            ui::BadgeTone::Neutral,
            t,
        ));
        if pack.update_available {
            status_badges = status_badges.child(ui::badge("Update", ui::BadgeTone::Warn, t));
        }

        let action_btn = if pack.update_available {
            ui::button(
                "Update",
                ui::ButtonVariant::Primary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.update_available = false;
                        s.server_logs
                            .push(format!("[Manager] Updated {} to latest.", p.name));
                    }
                },
            )
        } else if pack.installed {
            ui::button(
                "Installed",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.installed = false;
                    }
                },
            )
        } else {
            ui::button(
                "Install",
                ui::ButtonVariant::Primary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| {
                    if let Some(p) = s.extension_packs.get_mut(idx) {
                        p.installed = true;
                        s.server_logs
                            .push(format!("[Manager] Queued install for {}.", p.name));
                    }
                },
            )
        };

        list = list.child(
            t.outlined(
                row()
                    .key(format!("ext-{}", pack.id))
                    .w_full()
                    .padding(14.0)
                    .gap(14.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .center_y()
                                    .gap(8.0)
                                    .child(text(pack.name).font(Type::HEADING).color(t.p.ink))
                                    .child(
                                        text(format!("by {}", pack.author))
                                            .font(Type::SMALL)
                                            .color(t.p.faint),
                                    )
                                    .child(status_badges),
                            )
                            .child(text(pack.summary).font(Type::BODY).color(t.p.muted)),
                    )
                    .child(action_btn),
            ),
        );
    }
    list
}

/// Folders in the order people look for them; anything else follows by name.
const FOLDER_ORDER: [&str; 12] = [
    "diffusion_models",
    "checkpoints",
    "unet",
    "loras",
    "text_encoders",
    "clip",
    "vae",
    "upscale_models",
    "controlnet",
    "clip_vision",
    "embeddings",
    "latent_upscale_models",
];

/// A model folder's name as people say it.
pub fn folder_label(folder: &str) -> String {
    match folder {
        "diffusion_models" => "Diffusion models".into(),
        "checkpoints" => "Checkpoints".into(),
        "unet" => "UNet".into(),
        "loras" => "LoRAs".into(),
        "text_encoders" => "Text encoders".into(),
        "clip" => "CLIP".into(),
        "vae" => "VAE".into(),
        "vae_approx" => "Preview decoders".into(),
        "upscale_models" => "Upscalers".into(),
        "controlnet" => "ControlNet".into(),
        "clip_vision" => "CLIP vision".into(),
        "embeddings" => "Embeddings".into(),
        "latent_upscale_models" => "Latent upscalers".into(),
        other => {
            let mut words = other.replace(['_', '-'], " ");
            if let Some(first) = words.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            words
        }
    }
}

fn folder_rank(folder: &str) -> usize {
    FOLDER_ORDER.iter().position(|f| *f == folder).unwrap_or(FOLDER_ORDER.len())
}

/// The folder the Models page opens on: the first in the usual order that holds files.
pub fn first_model_folder(
    folders: &[String],
    library: &std::collections::BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let mut sorted: Vec<_> = folders.iter().collect();
    sorted.sort_by_key(|f| (folder_rank(f), f.to_string()));
    sorted
        .iter()
        .find(|f| library.get(f.as_str()).is_some_and(|files| !files.is_empty()))
        .or(sorted.first())
        .map(|f| f.to_string())
}

/// Shows `folder`, from the library when it has it, else asks the server.
fn open_model_folder(s: &mut StudioApp, folder: String) {
    s.active_model_folder = folder.clone();
    if let Some(files) = s.model_library.get(&folder) {
        s.model_files = files.clone();
        s.model_revision += 1;
        return;
    }
    if let (Some(rt), Some(client), Some(tx), Some(waker)) =
        (s.tokio_rt.clone(), s.client.clone(), s.tx.clone(), s.waker.clone())
    {
        let server = s.profile.url.clone();
        let folders = s.model_folders.clone();
        let epoch = s.connection_gen;
        rt.spawn(async move {
            let files: Vec<String> = client
                .request_json(&server, &format!("/models/{folder}"), "GET", None)
                .await
                .ok()
                .and_then(|v| v.as_array().cloned())
                .map(|arr| arr.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
                .unwrap_or_default();
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::ModelsLoaded { folders, folder, files }),
            ));
            waker();
        });
    }
}

/// The model library: folders down the left with how many files each holds, the open
/// folder's files on the right, each with the kind of model it is when that's known.
fn build_models_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.model_search.text.trim().to_ascii_lowercase();

    let mut folders: Vec<_> = s.model_folders.iter().collect();
    let count = |f: &str| s.model_library.get(f).map(Vec::len);
    folders.sort_by_key(|f| (count(f) == Some(0), folder_rank(f), f.to_string()));

    let mut nav = col().key("model-folders").w(220.0).gap(2.0);
    let mut shown_empty = false;
    for folder in folders {
        let n = count(folder);
        if n == Some(0) && !shown_empty {
            shown_empty = true;
            nav = nav.child(
                text("Empty")
                    .font(Type::SECTION)
                    .color(t.p.faint)
                    .pt(10.0)
                    .pb(2.0)
                    .px(10.0),
            );
        }
        let active = &s.active_model_folder == folder;
        let f = folder.clone();
        nav = nav.child(
            row()
                .key(format!("model-folder-{folder}"))
                .role("button")
                .label(folder_label(folder))
                .w_full()
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .cursor(Cursor::Pointer)
                .fill(if active { t.p.accent_bg } else { Color::TRANSPARENT })
                .hover(if active { t.p.accent_bg } else { t.p.hover })
                .on_press(move |s: &mut StudioApp| open_model_folder(s, f.clone()))
                .child(icon(&icons::FOLDER, 14.0).color(if active { t.p.accent_text } else { t.p.faint }))
                .child(
                    text(folder_label(folder))
                        .font(Type::LABEL)
                        .color(if active {
                            t.p.ink
                        } else if n == Some(0) {
                            t.p.faint
                        } else {
                            t.p.muted
                        })
                        .truncate(),
                )
                .child(spacer())
                .child(match n {
                    Some(n) if n > 0 => text(format!("{n}"))
                        .font(Type::NUM_SM)
                        .color(if active { t.p.accent_text } else { t.p.faint }),
                    _ => el(),
                }),
        );
    }

    let header = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            text(if s.active_model_folder.is_empty() {
                "Models".to_string()
            } else {
                folder_label(&s.active_model_folder)
            })
            .font(Type::HEADING)
            .color(t.p.ink),
        )
        .child(
            text(format!("{}", s.model_files.len()))
                .font(Type::NUM_LG)
                .color(t.p.faint),
        )
        .child(spacer())
        .child(
            TextInput::new(&s.model_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Filter files")
                .width(Some(220.0))
                .on_edit(|s: &mut StudioApp| &mut s.model_search)
                .build(k),
        );

    let files = rune::memo(
        "manager-model-files",
        (s.connection_gen, s.model_revision, &s.active_model_folder, &query, t.dark),
        || {
            let shown: Vec<_> = s
                .model_files
                .iter()
                .filter(|m| query.is_empty() || m.to_ascii_lowercase().contains(&query))
                .collect();
            if shown.is_empty() {
                return col()
                    .w_full()
                    .py(40.0)
                    .gap(6.0)
                    .center()
                    .child(icon(&icons::MODELS, 22.0).color(t.p.faint))
                    .child(
                        text(if s.model_folders.is_empty() {
                            "Connect to a server to see its models"
                        } else if s.model_files.is_empty() {
                            "Nothing in this folder"
                        } else {
                            "No files match"
                        })
                        .font(Type::BODY)
                        .color(t.p.muted),
                    );
            }
            let kinds = matches!(
                s.active_model_folder.as_str(),
                "checkpoints" | "diffusion_models" | "unet"
            );
            let mut list = col().w_full().gap(2.0);
            for file in shown {
                let (dir, name) = file.rsplit_once(['/', '\\']).unwrap_or(("", file));
                let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
                let family = comfy_core::capabilities::model_family(file);
                let kind = (kinds && family != comfy_core::capabilities::ModelFamily::Unknown)
                    .then(|| comfy_core::models::profile(family).name);
                list = list.child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(12.0)
                        .gap(10.0)
                        .center_y()
                        .radius(8.0)
                        .hover(t.p.hover)
                        .child(
                            el().size(28.0, 28.0)
                                .radius(8.0)
                                .fill(t.p.hover)
                                .center()
                                .child(icon(&icons::CHIP, 14.0).color(t.p.muted)),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(text(stem.to_string()).font(Type::LABEL).color(t.p.ink).truncate())
                                .child(if dir.is_empty() {
                                    el()
                                } else {
                                    text(dir.to_string()).font(Type::SMALL).color(t.p.faint).truncate()
                                }),
                        )
                        .child(match kind {
                            Some(kind) => ui::badge(kind, ui::BadgeTone::Neutral, t),
                            None => el(),
                        })
                        .child(text(ext.to_string()).font(Type::SMALL).color(t.p.faint).w(90.0).align(rune::Align::End)),
                );
            }
            list
        },
    );

    row()
        .key("models-library")
        .w_full()
        .gap(20.0)
        .child(nav)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(12.0)
                .child(header)
                .child(
                    col()
                        .w_full()
                        .padding(6.0)
                        .radius(StudioTheme::R_MD)
                        .fill(t.p.raised)
                        .border(1.0, t.p.line)
                        .child(files),
                ),
        )
}

fn build_launch_args_card(s: &StudioApp, t: &StudioTheme) -> El {
    let mut args_row = row().gap(8.0).center_y();
    for flag in [
        "--preview-method auto",
        "--enable-manager",
        "--highvram",
        "--lowvram",
        "--bf16-unet",
    ] {
        let f_owned = flag.to_string();
        let enabled = s
            .profile
            .launch_args
            .iter()
            .any(|a| flag.contains(a.as_str()));
        args_row = args_row.child(ui::chip(
            flag,
            "",
            enabled,
            false,
            false,
            t,
            move |s: &mut StudioApp| {
                let first = f_owned.split_whitespace().next().unwrap_or("").to_string();
                if s.profile.launch_args.contains(&first) {
                    s.profile.launch_args.retain(|x| x != &first);
                } else {
                    s.profile.launch_args.push(first);
                }
            },
        ));
    }

    col()
        .w_full()
        .gap(10.0)
        .child(ui::section_label("Launch arguments", t))
        .child(
            t.outlined(
                col()
                    .w_full()
                    .padding(16.0)
                    .gap(10.0)
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(args_row),
            ),
        )
}

fn build_snapshots_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let mut col_out = col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(12.0)
        .child(ui::section_label("Snapshots", t))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Capture pinned ComfyUI and custom node revisions before upgrading.")
                        .font(Type::BODY)
                        .color(t.p.muted),
                )
                .child(spacer())
                .child(
                    ui::button(
                        "Create snapshot",
                        ui::ButtonVariant::Primary,
                        ui::ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| {
                            let n = s.snapshots.len() + 1;
                            s.snapshots.insert(
                                0,
                                EnvironmentSnapshot {
                                    id: format!("snap-custom-{n}"),
                                    label: format!("Manual checkpoint #{n}"),
                                    created: "Just now".into(),
                                    comfy_version: "0.45.0".into(),
                                    node_packs: s
                                        .extension_packs
                                        .iter()
                                        .filter(|p| p.installed)
                                        .count(),
                                    active: false,
                                },
                            );
                        },
                    )
                    .key("create-snapshot"),
                ),
        );

    for (idx, snap) in s.snapshots.iter().enumerate() {
        col_out = col_out.child(
            t.outlined(
                row()
                    .w_full()
                    .padding(14.0)
                    .gap(12.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.raised)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .center_y()
                                    .gap(8.0)
                                    .child(
                                        text(snap.label.clone()).font(Type::HEADING).color(t.p.ink),
                                    )
                                    .child(if snap.active {
                                        ui::badge("Active", ui::BadgeTone::Ok, t)
                                    } else {
                                        ui::badge("Saved", ui::BadgeTone::Neutral, t)
                                    }),
                            )
                            .child(
                                text(format!(
                                    "{} · {} · ComfyUI {} · {} node packs",
                                    snap.id, snap.created, snap.comfy_version, snap.node_packs
                                ))
                                .font(Type::SMALL)
                                .color(t.p.muted),
                            ),
                    )
                    .child(ui::button(
                        if snap.active { "Current" } else { "Restore" },
                        ui::ButtonVariant::Secondary,
                        ui::ButtonSize::Sm,
                        snap.active,
                        t,
                        move |s: &mut StudioApp| {
                            for (i, item) in s.snapshots.iter_mut().enumerate() {
                                item.active = i == idx;
                            }
                            s.server_logs.push(
                                "[Snapshot] Staged restore-snapshot.json for next ComfyUI restart."
                                    .into(),
                            );
                        },
                    )),
            ),
        );
    }
    col_out
}

fn build_terminal_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut term = col()
        .w_full()
        .padding(16.0)
        .gap(6.0)
        .radius(6.0)
        .fill(t.p.well);

    for line in &s.server_logs {
        term = term.child(
            text(line.clone())
                .font(Type::SMALL)
                .color(t.p.ink)
                .selectable(true)
                .selection_color(k.selection()),
        );
    }

    col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(12.0)
        .child(ui::section_label("Server logs", t))
        .child(t.outlined(term))
}

fn labeled_input(
    k: &rune_kit::Kit,
    t: &StudioTheme,
    label: &str,
    placeholder: &str,
    edit: &rune::TextEdit,
    access: fn(&mut StudioApp) -> &mut rune::TextEdit,
) -> El {
    row()
        .w_full()
        .center_y()
        .gap(12.0)
        .child(
            el().w(120.0)
                .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted)),
        )
        .child(
            el().grow(1.0).min_w(0.0).child(
                TextInput::new(edit)
                    .label(label)
                    .placeholder(placeholder)
                    .width(None)
                    .on_edit(access)
                    .build(k),
            ),
        )
}

fn version_fact(label: &str, value: &str, t: &StudioTheme) -> El {
    row()
        .center_y()
        .gap(8.0)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.faint))
        .child(text(value.to_string()).font(Type::SMALL).color(t.p.ink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn models_open_on_the_first_folder_that_holds_files() {
        let folders: Vec<String> = ["checkpoints", "loras", "diffusion_models", "vae"]
            .map(String::from)
            .to_vec();
        let mut library = BTreeMap::from([
            ("checkpoints".to_string(), vec![]),
            ("diffusion_models".to_string(), vec![]),
            ("loras".to_string(), vec!["a.safetensors".to_string()]),
            ("vae".to_string(), vec!["b.safetensors".to_string()]),
        ]);
        assert_eq!(first_model_folder(&folders, &library).as_deref(), Some("loras"));
        library.insert("diffusion_models".into(), vec!["c.safetensors".into()]);
        assert_eq!(first_model_folder(&folders, &library).as_deref(), Some("diffusion_models"));
        assert_eq!(folder_label("upscale_models"), "Upscalers");
        assert_eq!(folder_label("model_patches"), "Model patches");
    }
}
