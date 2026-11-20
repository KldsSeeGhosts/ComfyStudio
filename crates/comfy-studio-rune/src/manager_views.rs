use crate::brand;
use crate::pixel_icons;
use crate::state::{EnvironmentSnapshot, ManagerSection, StudioApp, WorkerMessage};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use comfy_core::types::{ConnectionState, ServiceState};
use rune::{
    Color, El, ScrollSpec, Shape, canvas, col, el, row, spacer, text,
};
use rune_kit::{SegmentedControl, TextInput};
use serde_json::Value;

fn rgb_to_color([r, g, b]: brand::Rgb) -> Color {
    Color {
        r: rune::color::srgb_decode(r as f32 / 255.0),
        g: rune::color::srgb_decode(g as f32 / 255.0),
        b: rune::color::srgb_decode(b as f32 / 255.0),
        a: 1.0,
    }
}

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn rect_shape(shape: Shape, x: f32, y: f32, w: f32, h: f32, color: Color) -> Shape {
    shape.fill([[x, y], [x + w, y], [x + w, y + h], [x, y + h]], color)
}

fn build_harbour_hero(s: &StudioApp, t: &StudioTheme) -> El {
    const W: f32 = 960.0;
    const H: f32 = 144.0;
    const CELL: f32 = 3.0;
    const WATERLINE_Y: f32 = 108.0;

    let connected = s.demo_mode || s.connection == ConnectionState::Connected;
    let night = t.dark;

    let mut shape = Shape::new().view_box(W, H);

    // 4-step sky gradient
    let sky_band_h = WATERLINE_Y / 4.0;
    for step in 0..4 {
        let c = mix_color(t.p.sky_top, t.p.sky_bottom, step as f32 / 3.0);
        shape = rect_shape(shape, 0.0, step as f32 * sky_band_h, W, sky_band_h + 0.5, c);
    }

    // Stars & crescent moon at night, sun & clouds by day
    if night {
        let stars: [(f32, f32, bool); 16] = [
            (28.0, 18.0, false),
            (114.0, 27.0, true),
            (168.0, 12.0, false),
            (234.0, 33.0, false),
            (291.0, 15.0, false),
            (366.0, 24.0, true),
            (432.0, 12.0, false),
            (498.0, 30.0, false),
            (564.0, 18.0, false),
            (627.0, 27.0, true),
            (696.0, 15.0, false),
            (753.0, 36.0, false),
            (816.0, 21.0, false),
            (879.0, 15.0, true),
            (924.0, 30.0, false),
            (195.0, 48.0, false),
        ];
        for (sx, sy, is_brass) in stars {
            shape = rect_shape(
                shape,
                sx,
                sy,
                CELL,
                CELL,
                if is_brass { t.p.brass } else { t.p.star },
            );
        }
        // Crescent moon at top right
        let mx = 885.0;
        let my = 18.0;
        for dy in 0..5 {
            for dx in 0..5 {
                let fx = dx as f32 - 2.0;
                let fy = dy as f32 - 2.0;
                let disc = fx * fx + fy * fy <= 4.5;
                let bite = (fx - 1.1) * (fx - 1.1) + (fy + 0.5) * (fy + 0.5) <= 2.5;
                if disc && !bite {
                    shape = rect_shape(
                        shape,
                        mx + dx as f32 * CELL,
                        my + dy as f32 * CELL,
                        CELL,
                        CELL,
                        t.p.star,
                    );
                }
            }
        }
    } else {
        // Day sun
        let sx = 876.0;
        let sy = 18.0;
        for dy in 0..5 {
            for dx in 0..5 {
                let fx = dx as f32 - 2.0;
                let fy = dy as f32 - 2.0;
                if fx * fx + fy * fy <= 5.0 {
                    shape = rect_shape(
                        shape,
                        sx + dx as f32 * CELL,
                        sy + dy as f32 * CELL,
                        CELL,
                        CELL,
                        t.p.brass,
                    );
                }
            }
        }
        // Two flat pixel clouds
        for (cx, cy) in [(260.0, 21.0), (610.0, 30.0)] {
            shape = rect_shape(shape, cx + CELL, cy, 12.0 * CELL, CELL, t.p.star);
            shape = rect_shape(shape, cx, cy + CELL, 16.0 * CELL, CELL, t.p.star);
            shape = rect_shape(shape, cx + 2.0 * CELL, cy + 2.0 * CELL, 11.0 * CELL, CELL, t.p.crest);
        }
    }

    // Sea strip (two-tone water + crest dashes)
    shape = rect_shape(shape, 0.0, WATERLINE_Y, W, 15.0, t.p.water);
    shape = rect_shape(shape, 0.0, WATERLINE_Y + 15.0, W, H - (WATERLINE_Y + 15.0), t.p.water_deep);
    let mut cx = 9.0;
    while cx < W - 18.0 {
        shape = rect_shape(shape, cx, WATERLINE_Y, 9.0, CELL, t.p.crest);
        cx += 33.0;
    }

    // Lighthouse on a stone pier (left side, x = 54)
    let lx = 60.0;
    // Stone pier
    shape = rect_shape(shape, 24.0, WATERLINE_Y - 6.0, 72.0, 9.0, t.p.frame);
    shape = rect_shape(shape, 27.0, WATERLINE_Y - 3.0, 66.0, 6.0, t.p.muted.alpha(0.55));
    // Tapered tower (6 pixel rows high above pier)
    let tower_bottom = WATERLINE_Y - 6.0;
    let tower_rows: [(f32, f32, Color); 7] = [
        (lx - 9.0, 18.0, t.p.ink),
        (lx - 9.0, 18.0, t.p.coral),
        (lx - 7.5, 15.0, t.p.ink),
        (lx - 7.5, 15.0, t.p.ink),
        (lx - 6.0, 12.0, t.p.coral),
        (lx - 6.0, 12.0, t.p.ink),
        (lx - 6.0, 12.0, t.p.ink),
    ];
    for (i, (rx, rw, rc)) in tower_rows.iter().enumerate() {
        let ry = tower_bottom - (i as f32 + 1.0) * 6.0;
        shape = rect_shape(shape, *rx, ry, *rw, 6.0, *rc);
    }
    let gallery_y = tower_bottom - 7.0 * 6.0;
    // Gallery deck & lantern room
    shape = rect_shape(shape, lx - 9.0, gallery_y - 3.0, 18.0, 3.0, t.p.frame);
    let lamp_y = gallery_y - 12.0;
    let lamp_color = if connected { t.p.coral } else { t.p.deep };
    shape = rect_shape(shape, lx - 6.0, lamp_y, 12.0, 9.0, t.p.frame);
    shape = rect_shape(shape, lx - 3.0, lamp_y + 1.5, 6.0, 6.0, lamp_color);
    // Roof cap
    shape = rect_shape(shape, lx - 6.0, lamp_y - 3.0, 12.0, 3.0, t.p.coral);
    shape = rect_shape(shape, lx - 3.0, lamp_y - 6.0, 6.0, 3.0, t.p.coral);

    // Light beam when connected
    if connected {
        let beam_c1 = t.p.coral.alpha(0.24);
        let beam_c2 = t.p.brass.alpha(0.14);
        shape = rect_shape(shape, lx + 9.0, lamp_y + 1.5, 36.0, 6.0, beam_c1);
        shape = rect_shape(shape, lx + 45.0, lamp_y - 1.5, 54.0, 12.0, beam_c2);
    }

    // Distant sails for model folders (up to 5)
    let folders: Vec<&str> = s.model_folders.iter().take(5).map(String::as_str).collect();
    let sail_xs = [235.0f32, 390.0, 545.0, 700.0, 845.0];
    for (idx, folder) in folders.iter().enumerate() {
        let sx = sail_xs[idx];
        let sy = WATERLINE_Y - 7.0 * CELL;
        let is_active = *folder == s.active_model_folder;
        let mut sail_pixels = Vec::new();
        brand::distant_sail(night, |px, py, rgb| {
            sail_pixels.push((px, py, rgb));
        });
        for (px, py, rgb) in sail_pixels {
            let base_c = rgb_to_color(rgb);
            let tinted = if is_active {
                mix_color(base_c, t.p.coral, 0.35)
            } else {
                mix_color(base_c, t.p.sky_bottom, 0.20)
            };
            shape = rect_shape(
                shape,
                sx + px as f32 * CELL,
                sy + py as f32 * CELL,
                CELL,
                CELL,
                tinted,
            );
        }
    }

    // Overlay pixel name tags for lighthouse + model folder boats
    let mut overlay = el().w_full().h(H);
    let server_tag = if s.profile.name.trim().is_empty() {
        "SERVER".to_string()
    } else {
        s.profile.name.trim().to_ascii_uppercase()
    };
    overlay = overlay.child(
        t.outlined(
            row()
                .absolute(102.0, 26.0)
                .center_y()
                .gap(5.0)
                .px(7.0)
                .py(2.0)
                .radius(4.0)
                .fill(t.p.deep.alpha(0.90))
                .child(
                    el().size(6.0, 6.0)
                        .fill(if connected { t.p.coral } else { t.p.danger }),
                )
                .child(text(server_tag).font(Type::PX).color(t.p.ink)),
        ),
    );

    for (idx, folder) in folders.iter().enumerate() {
        let sx = sail_xs[idx];
        let is_active = *folder == s.active_model_folder;
        overlay = overlay.child(
            el().absolute((sx - 18.0).max(160.0), WATERLINE_Y - 46.0)
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(t.p.deep.alpha(0.86))
                .border(1.0, if is_active { t.p.coral } else { t.p.frame })
                .child(
                    text(folder.to_ascii_uppercase())
                        .font(Type::PX)
                        .color(if is_active { t.p.coral } else { t.p.muted }),
                ),
        );
    }

    t.framed(
        el().key("server-harbour-hero")
            .w_full()
            .h(H)
            .radius(6.0)
            .clip_rounded(4.0)
            .child(canvas(shape).w_full().h(H).inert())
            .child(overlay),
    )
}

pub fn build_server_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let (conn_label, conn_tone) = if s.demo_mode {
        ("DEMO", ui::BadgeTone::Warn)
    } else {
        match s.connection {
            ConnectionState::Connected => ("CONNECTED", ui::BadgeTone::Ok),
            ConnectionState::Connecting => ("CONNECTING", ui::BadgeTone::Warn),
            ConnectionState::Denied => ("AUTH DENIED", ui::BadgeTone::Danger),
            ConnectionState::Disconnected => ("OFFLINE", ui::BadgeTone::Danger),
        }
    };

    let (svc_label, svc_tone) = match s.service_state {
        ServiceState::Active => ("RUNNING", ui::BadgeTone::Ok),
        ServiceState::Inactive => ("STOPPED", ui::BadgeTone::Neutral),
        ServiceState::Activating => ("STARTING", ui::BadgeTone::Warn),
        ServiceState::Deactivating => ("STOPPING", ui::BadgeTone::Warn),
        ServiceState::Failed => ("FAILED", ui::BadgeTone::Danger),
        ServiceState::Error => ("UNREACHABLE", ui::BadgeTone::Danger),
        ServiceState::Unset | ServiceState::Unknown => ("UNCHECKED", ui::BadgeTone::Neutral),
    };

    // Server profile selector: one chip per saved profile, add and remove buttons.
    let mut profile_row = row().w_full().center_y().gap(6.0);
    for (idx, prof) in s.server_profiles.iter().enumerate() {
        let name = if prof.name.trim().is_empty() {
            format!("PROFILE {}", idx + 1)
        } else {
            prof.name.trim().to_ascii_uppercase()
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
            &pixel_icons::PLUS,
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
                &pixel_icons::CLOSE,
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
        .child(ui::section_label("CONNECTION", t))
        .child(
            t.framed(
                col()
                    .w_full()
                    .padding(18.0)
                    .gap(10.0)
                    .radius(6.0)
                    .fill(t.p.card)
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
                        "comfyui.service or path to .bat",
                        &s.profile_service_edit,
                        |s| &mut s.profile_service_edit,
                    ))
                    .child(
                        row()
                            .w_full()
                            .pt(4.0)
                            .center_y()
                            .child(spacer())
                            .child(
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
        .child(ui::section_label("SERVICE", t))
        .child(
            t.framed(
                col()
                    .w_full()
                    .padding(18.0)
                    .gap(12.0)
                    .radius(6.0)
                    .fill(t.p.card)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .child(text("ComfyUI service").font(Type::HEADING).color(t.p.ink))
                            .child(spacer())
                            .child(ui::badge(svc_label, svc_tone, t)),
                    )
                    .child(
                        text("Start, restart, or stop the remote systemd unit or local launcher.")
                            .font(Type::SMALL)
                            .color(t.p.muted),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(
                                ui::button(
                                    "Start",
                                    ui::ButtonVariant::Primary,
                                    ui::ButtonSize::Sm,
                                    false,
                                    t,
                                    |s: &mut StudioApp| s.trigger_service_action("start"),
                                )
                            )
                            .child(
                                ui::button(
                                    "Restart",
                                    ui::ButtonVariant::Secondary,
                                    ui::ButtonSize::Sm,
                                    false,
                                    t,
                                    |s: &mut StudioApp| {
                                        s.trigger_service_action("restart")
                                    },
                                )
                            )
                            .child(
                                ui::button(
                                    "Stop",
                                    ui::ButtonVariant::Danger,
                                    ui::ButtonSize::Sm,
                                    false,
                                    t,
                                    |s: &mut StudioApp| s.trigger_service_action("stop"),
                                )
                            ),
                    ),
            ),
        )
        .child(
            t.framed(
                row()
                    .w_full()
                    .padding(14.0)
                    .gap(10.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.card)
                    .child(
                        ui::pixel_switch(s.demo_mode, false, t, |s: &mut StudioApp| {
                                if s.demo_mode {
                                    s.leave_demo();
                                } else {
                                    s.enter_demo();
                                }
                                s.save_settings();
                            })
                        .key("server-demo-switch"),
                    )
                    .child(
                        text("Use demo workspace")
                            .font(Type::LABEL)
                            .color(t.p.ink),
                    ),
            ),
        );

    // SYSTEM card (GPU, VRAM as pixel blocks, versions)
    let system_section = if let Some(stats) = &s.stats {
        let dev = stats.devices.first();
        let gpu_name = dev.map(|d| d.name.as_str()).unwrap_or("Unknown GPU");
        let (used_gb, tot_gb, ratio) = if let Some(d) = dev {
            let u = d.vram_total.saturating_sub(d.vram_free) as f64 / (1u64 << 30) as f64;
            let tot = d.vram_total.max(1) as f64 / (1u64 << 30) as f64;
            (u, tot, (u / tot).clamp(0.0, 1.0) as f32)
        } else {
            (0.0, 0.0, 0.0)
        };

        const TOTAL_BLOCKS: usize = 24;
        let filled_blocks = ((ratio * TOTAL_BLOCKS as f32).round() as usize).min(TOTAL_BLOCKS);
        let fill_color = if ratio > 0.85 { t.p.danger } else if ratio > 0.65 { t.p.brass } else { t.p.sea };
        let mut vram_blocks = row().gap(3.0).center_y();
        for idx in 0..TOTAL_BLOCKS {
            let filled = idx < filled_blocks;
            vram_blocks = vram_blocks.child(
                el().size(12.0, 14.0)
                    .radius(2.0)
                    .fill(if filled { fill_color } else { t.p.slider_fill })
                    .border(1.0, if filled { t.p.frame } else { t.p.line }),
            );
        }

        col()
            .w_full()
            .gap(10.0)
            .child(ui::section_label("SYSTEM", t))
            .child(
                t.framed(
                    col()
                        .w_full()
                        .padding(18.0)
                        .gap(12.0)
                        .radius(6.0)
                        .fill(t.p.card)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .child(text(gpu_name.to_string()).font(Type::HEADING).color(t.p.ink))
                                .child(spacer())
                                .child(ui::badge(
                                    &format!("{used_gb:.1} / {tot_gb:.1} GB VRAM"),
                                    ui::BadgeTone::Ok,
                                    t,
                                )),
                        )
                        .child(vram_blocks)
                        .child(el().w_full().h(1.0).fill(t.p.line))
                        .child(
                            row()
                                .w_full()
                                .gap(24.0)
                                .child(version_fact("COMFYUI", &stats.system.comfyui_version, t))
                                .child(version_fact("PYTHON", &stats.system.python_version, t))
                                .child(version_fact(
                                    "NODE TYPES",
                                    &format!("{}", s.definitions.len()),
                                    t,
                                )),
                        ),
                ),
            )
    } else {
        col().w_full()
    };

    let page_header = row()
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(text("Server").font(Type::TITLE).color(t.p.ink))
        .child(ui::badge(conn_label, conn_tone, t))
        .child(spacer())
        .child(
            text(s.profile.url.clone())
                .font(Type::PX)
                .color(t.p.muted),
        );

    // Local logs card: tails the local launcher's comfyui-studio.log.
    let logs_card = col()
        .w_full()
        .gap(10.0)
        .child(ui::section_label("LOCAL LOGS", t))
        .child(
            ui::card_surface(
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
                            .fill(t.p.deep);
                        for line in &s.local_log_lines {
                            term = term.child(
                                text(line.clone())
                                    .font(Type::PX)
                                    .color(t.p.ink)
                                    .selectable(true)
                                    .selection_color(k.selection()),
                            );
                        }
                        el().child(term)
                    }),
            ),
        );

    let page_body = col()
        .w_full()
        .max_w(1040.0)
        .padding(24.0)
        .gap(18.0)
        .child(build_harbour_hero(s, t))
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(conn_card)
                .child(service_col),
        )
        .child(system_section)
        .child(logs_card);

    col()
        .key("server-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.panel)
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
    let k = &t.kit;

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
            .child(ui::badge(
                &format!("{} FILES", s.model_files.len()),
                ui::BadgeTone::Neutral,
                t,
            ))
            .child(spacer());

        let content = col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(18.0)
            .child(build_models_tab(s, t))
            .child(build_launch_args_card(s, t));

        return col()
            .key("manager-page")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(t.p.panel)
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
        .child(text("Models & Manager").font(Type::TITLE).color(t.p.ink))
        .child(ui::badge("DEMO", ui::BadgeTone::Warn, t))
        .child(spacer())
        .child(
            SegmentedControl::new(
                &["Custom nodes", "Model library", "Snapshots", "Server logs"],
                Some(sec_idx),
            )
            .label("Manager section")
            .width(Some(460.0))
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
        );

    let content = match s.manager_section {
        ManagerSection::Extensions => build_extensions_tab(s, t),
        ManagerSection::Models => col()
            .w_full()
            .max_w(1040.0)
            .padding(24.0)
            .gap(18.0)
            .child(build_models_tab(s, t))
            .child(build_launch_args_card(s, t)),
        ManagerSection::Snapshots => build_snapshots_tab(s, t),
        ManagerSection::Terminal => build_terminal_tab(s, t),
    };

    col()
        .key("manager-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.panel)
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
        .child(ui::section_label("CUSTOM NODES", t));

    for (idx, pack) in s.extension_packs.iter().enumerate() {
        let mut status_badges = row().center_y().gap(6.0);
        status_badges = status_badges.child(ui::badge(
            &format!("V{}", pack.version),
            ui::BadgeTone::Neutral,
            t,
        ));
        if pack.update_available {
            status_badges = status_badges.child(ui::badge(
                "UPDATE",
                ui::BadgeTone::Warn,
                t,
            ));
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
            t.framed(
                row()
                    .key(format!("ext-{}", pack.id))
                    .w_full()
                    .padding(14.0)
                    .gap(14.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.card)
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

fn build_models_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.model_search.text.trim().to_ascii_lowercase();

    let mut folder_pills = row().gap(8.0).center_y();
    for folder in &s.model_folders {
        let f_clone = folder.clone();
        let active = &s.active_model_folder == folder;
        folder_pills = folder_pills.child(
            ui::chip(
                &folder.to_ascii_uppercase(),
                "",
                active,
                false,
                false,
                t,
                move |s: &mut StudioApp| {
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
                    } else if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
                        s.tokio_rt.clone(),
                        s.client.clone(),
                        s.tx.clone(),
                        s.waker.clone(),
                    ) {
                        let server = s.profile.url.clone();
                        let folders = s.model_folders.clone();
                        let folder = f_clone.clone();
                        let epoch = s.connection_gen;
                        rt.spawn(async move {
                            let files: Vec<String> = client
                                .request_json(&server, &format!("/models/{folder}"), "GET", None)
                                .await
                                .ok()
                                .and_then(|v| v.as_array().cloned())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(Value::as_str)
                                        .map(ToOwned::to_owned)
                                        .collect()
                                })
                                .unwrap_or_default();
                            let _ = tx.send(WorkerMessage::Scoped(
                                epoch,
                                Box::new(WorkerMessage::ModelsLoaded {
                                    folders,
                                    folder,
                                    files,
                                }),
                            ));
                            waker();
                        });
                    }
                },
            ),
        );
    }

    let body = col()
        .w_full()
        .gap(12.0)
        .child(ui::section_label("MODELS", t))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(folder_pills)
                .child(spacer())
                .child(
                    TextInput::new(&s.model_search)
                        .leading_icon(&pixel_icons::SEARCH)
                        .placeholder("Filter models...")
                        .width(Some(240.0))
                        .on_edit(|s: &mut StudioApp| &mut s.model_search)
                        .build(k),
                ),
        );

    let filtered_files: Vec<&String> = s
        .model_files
        .iter()
        .filter(|m| query.is_empty() || m.to_ascii_lowercase().contains(&query))
        .collect();

    if filtered_files.is_empty() {
        return body.child(
            t.framed(
                col()
                    .w_full()
                    .padding(28.0)
                    .gap(6.0)
                    .center()
                    .radius(6.0)
                    .fill(t.p.card)
                    .child(
                        text(if s.model_files.is_empty() {
                            "No models loaded. Connect to a server to browse models."
                        } else {
                            "No matching models."
                        })
                        .font(Type::BODY)
                        .color(t.p.muted),
                    ),
            ),
        );
    }

    let mut card = col().w_full().radius(6.0).fill(t.p.card);
    for (i, file) in filtered_files.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().w_full().h(1.0).fill(t.p.line));
        }
        let ext = file
            .rsplit('.')
            .next()
            .unwrap_or("bin")
            .to_ascii_uppercase();
        card = card.child(
            row()
                .w_full()
                .px(16.0)
                .py(11.0)
                .center_y()
                .gap(10.0)
                .child(ui::badge(&ext, ui::BadgeTone::Ok, t))
                .child(text(file.clone()).font(Type::LABEL).color(t.p.ink))
                .child(spacer())
                .child(
                    text(format!("models/{}", s.active_model_folder))
                        .font(Type::PX)
                        .color(t.p.faint),
                ),
        );
    }
    body.child(t.framed(card))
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
        let enabled = s.profile.launch_args.iter().any(|a| flag.contains(a.as_str()));
        args_row = args_row.child(
            ui::chip(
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
            ),
        );
    }

    col()
        .w_full()
        .gap(10.0)
        .child(ui::section_label("LAUNCH ARGUMENTS", t))
        .child(
            t.framed(
                col()
                    .w_full()
                    .padding(16.0)
                    .gap(10.0)
                    .radius(6.0)
                    .fill(t.p.card)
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
        .child(ui::section_label("SNAPSHOTS", t))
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
            t.framed(
                row()
                    .w_full()
                    .padding(14.0)
                    .gap(12.0)
                    .center_y()
                    .radius(6.0)
                    .fill(t.p.card)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .center_y()
                                    .gap(8.0)
                                    .child(
                                        text(snap.label.clone())
                                            .font(Type::HEADING)
                                            .color(t.p.ink),
                                    )
                                    .child(if snap.active {
                                        ui::badge("ACTIVE", ui::BadgeTone::Ok, t)
                                    } else {
                                        ui::badge("SAVED", ui::BadgeTone::Neutral, t)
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
                    .child(
                        ui::button(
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
                        ),
                    ),
            ),
        );
    }
    col_out
}

fn build_terminal_tab(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let mut term = col().w_full().padding(16.0).gap(6.0).radius(6.0).fill(t.p.deep);

    for line in &s.server_logs {
        term = term.child(
            text(line.clone())
                .font(Type::PX)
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
        .child(ui::section_label("SERVER LOGS", t))
        .child(t.framed(term))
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
            el().w(120.0).child(
                text(label.to_ascii_uppercase())
                    .font(Type::PX_LABEL)
                    .color(t.p.muted),
            ),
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
        .child(
            text(label.to_ascii_uppercase())
                .font(Type::PX_LABEL)
                .color(t.p.faint),
        )
        .child(
            text(value.to_string())
                .font(Type::PX)
                .color(t.p.ink),
        )
}
