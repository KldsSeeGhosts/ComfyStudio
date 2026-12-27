use crate::icons;
use crate::state::{Page, SaveMode, StudioApp};
use crate::theme::{AppearanceMode, StudioTheme, Type};
use crate::ui::{self, ButtonSize, ButtonVariant};
use crate::updates::{self, Platform};
use comfy_core::tags::TagStyle;
use comfy_core::types::PreviewMethod;
use rune::{Color, Cursor, El, col, el, icon, row, scene_clock, spacer, text};
use rune_kit::TextInput;

pub fn mount_dialogs(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) {
    let k = &t.kit;
    let p = &t.p;

    // 1. Command Palette (Cmd+K)
    if s.palette_open {
        let query = s.palette_search.text.trim().to_ascii_lowercase();
        let mut commands: Vec<(String, String, String, Box<dyn Fn(&mut StudioApp)>)> = vec![
            (
                "Generate".to_string(),
                "Actions".to_string(),
                "mod+enter".to_string(),
                Box::new(|s| s.generate(scene_clock().now)),
            ),
            (
                "Switch to Studio app mode".to_string(),
                "Workspace".to_string(),
                "mod+1".to_string(),
                Box::new(|s| {
                    s.page = Page::Studio;
                    s.leave_graph_mode();
                }),
            ),
            (
                "Switch to node graph".to_string(),
                "Workspace".to_string(),
                "mod+g".to_string(),
                Box::new(|s| {
                    s.page = Page::Studio;
                    s.enter_graph_mode();
                }),
            ),
            (
                "Open gallery".to_string(),
                "Navigation".to_string(),
                "mod+2".to_string(),
                Box::new(|s| s.page = Page::Gallery),
            ),
            (
                "Open workflows".to_string(),
                "Navigation".to_string(),
                "mod+3".to_string(),
                Box::new(|s| s.page = Page::Workflows),
            ),
            (
                if s.demo_mode {
                    "Open manager".to_string()
                } else {
                    "Open models".to_string()
                },
                "Navigation".to_string(),
                "mod+4".to_string(),
                Box::new(|s| s.page = Page::Manager),
            ),
            (
                "Open server".to_string(),
                "Navigation".to_string(),
                "mod+5".to_string(),
                Box::new(|s| s.page = Page::Server),
            ),
            (
                "New workflow tab".to_string(),
                "Workspace".to_string(),
                "mod+t".to_string(),
                Box::new(|s| s.new_workflow_tab()),
            ),
            (
                "Toggle Tune drawer".to_string(),
                "Studio".to_string(),
                "mod+e".to_string(),
                Box::new(|s| {
                    s.tune_drawer_open = !s.tune_drawer_open;
                    s.inspector.set_open(false);
                }),
            ),
            (
                "Save recipe or workflow".to_string(),
                "Actions".to_string(),
                "mod+s".to_string(),
                Box::new(|s| s.save_dialog_open = true),
            ),
            (
                "Keyboard shortcuts".to_string(),
                "General".to_string(),
                "?".to_string(),
                Box::new(|s| s.shortcut_sheet_open = true),
            ),
        ];
        for w in s.workflows.iter().cloned().collect::<Vec<_>>() {
            let id = w.id.clone();
            commands.push((
                format!("Use workflow {}", s.preset_name(&w)),
                "Workflows".to_string(),
                String::new(),
                Box::new(move |s: &mut StudioApp| {
                    s.page = Page::Studio;
                    s.leave_graph_mode();
                    s.pick_workflow(&id);
                }),
            ));
        }

        let mut results_col = col().w_full().gap(4.0).px(12.0).pb(12.0);
        for (idx, (label, group, keybind, action)) in commands.into_iter().enumerate() {
            if !query.is_empty()
                && !label.to_ascii_lowercase().contains(&query)
                && !group.to_ascii_lowercase().contains(&query)
            {
                continue;
            }
            results_col = results_col.child(
                row()
                    .key(format!("pal-item-{idx}"))
                    .role("button")
                    .label(&label)
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(4.0)
                    .hover(p.accent_bg)
                    .cursor(Cursor::Pointer)
                    .center_y()
                    .on_press(move |s: &mut StudioApp| {
                        s.palette_open = false;
                        action(s);
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text(label).font(Type::LABEL).color(p.ink))
                            .child(text(group).font(Type::SMALL).color(p.faint)),
                    )
                    .child(ui::keycap(&keybind, t)),
            );
        }

        let body = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(10.0)
            .child(
                row().w_full().px(16.0).child(
                    TextInput::new(&s.palette_search)
                        .leading_icon(&icons::SEARCH)
                        .placeholder("Type a command, workflow, or view...")
                        .width(None)
                        .on_edit(|s: &mut StudioApp| &mut s.palette_search)
                        .build(k)
                        .key("palette-input"),
                ),
            )
            .child(el_scroll("palette-scroll", results_col));

        mount_framed_dialog(
            "command-palette",
            "Commands and workflows",
            520.0,
            Some(420.0),
            t,
            |s| s.palette_open = false,
            body,
            layer,
        );
    }

    // 2. Save Dialog (Cmd+S)
    if s.save_dialog_open {
        let mode_idx = match s.save_mode {
            SaveMode::Recipe => 0,
            SaveMode::NewWorkflow => 1,
            SaveMode::UpdateWorkflow => 2,
        };
        let mode_desc = match s.save_mode {
            SaveMode::Recipe => {
                "A Comfy Studio recipe: prompt values, pinned controls and bypassed LoRAs, without touching the server workflow file."
            }
            SaveMode::NewWorkflow => {
                "A new ComfyUI workflow file in workflows/ on the server, with current values written back when the round-trip is verified."
            }
            SaveMode::UpdateWorkflow => {
                "Overwrite the server workflow file this tab came from; the previous file is backed up first."
            }
        };
        let name_label = match s.save_mode {
            SaveMode::Recipe => "Recipe name",
            SaveMode::NewWorkflow => "Workflow name",
            SaveMode::UpdateWorkflow => "Saved as",
        };

        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(ui::section_label("Save as", t))
                    .child(ui::segmented(
                        &["Recipe", "New workflow", "Update file"],
                        mode_idx,
                        t,
                        |s: &mut StudioApp, idx| {
                            s.save_mode = match idx {
                                1 => SaveMode::NewWorkflow,
                                2 => SaveMode::UpdateWorkflow,
                                _ => SaveMode::Recipe,
                            };
                        },
                    )),
            )
            .child(text(mode_desc).font(Type::SMALL).color(p.muted).wrap())
            .child(
                TextInput::new(&s.save_name_edit)
                    .label(name_label)
                    .placeholder("My studio recipe")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.save_name_edit)
                    .build(k)
                    .key("save-name-input"),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .pt(4.0)
                    .child(spacer())
                    .child(ui::button(
                        "Cancel",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| s.save_dialog_open = false,
                    ))
                    .child(
                        ui::button(
                            "Save",
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
                            false,
                            t,
                            |s: &mut StudioApp| s.save_recipe_to_server_or_local(),
                        )
                        .key("confirm-save-btn"),
                    ),
            );

        mount_framed_dialog(
            "save-dialog",
            "Save workflow recipe",
            440.0,
            None,
            t,
            |s| s.save_dialog_open = false,
            body,
            layer,
        );
    }

    // 3. Settings Sheet (Cmd+,)
    if s.settings_open {
        let app_idx = match s.appearance {
            AppearanceMode::System => 0,
            AppearanceMode::Light => 1,
            AppearanceMode::Dark => 2,
        };
        let prev_idx = match s.preview_method {
            PreviewMethod::Auto => 0,
            PreviewMethod::Taesd => 1,
            PreviewMethod::Latent2rgb => 2,
            PreviewMethod::None => 3,
        };
        let tag_idx = match s.tag_style {
            TagStyle::Spaces => 0,
            TagStyle::Underscores => 1,
        };

        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(14.0)
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(ui::section_label("Appearance", t))
                    .child(ui::segmented(
                        &["Match system", "Light", "Dark"],
                        app_idx,
                        t,
                        |s: &mut StudioApp, idx| {
                            s.appearance = match idx {
                                0 => AppearanceMode::System,
                                1 => AppearanceMode::Light,
                                _ => AppearanceMode::Dark,
                            };
                            s.save_settings();
                        },
                    )),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(ui::section_label("Live preview decoder", t))
                    .child(ui::segmented(
                        &["Auto", "TAESD", "Latent2RGB", "Off"],
                        prev_idx,
                        t,
                        |s: &mut StudioApp, idx| {
                            s.preview_method = match idx {
                                0 => PreviewMethod::Auto,
                                1 => PreviewMethod::Taesd,
                                2 => PreviewMethod::Latent2rgb,
                                _ => PreviewMethod::None,
                            };
                            s.save_settings();
                        },
                    )),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(ui::section_label("Tag insertion style", t))
                    .child(ui::segmented(
                        &["Spaces (long hair)", "Underscores (long_hair)"],
                        tag_idx,
                        t,
                        |s: &mut StudioApp, idx| {
                            s.tag_style = if idx == 0 {
                                TagStyle::Spaces
                            } else {
                                TagStyle::Underscores
                            };
                        },
                    )),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        text("Run Vary and Upscale on press")
                            .font(Type::LABEL)
                            .color(p.ink),
                    )
                    .child(spacer())
                    .child(
                        ui::switch(s.run_on_press, false, t, |s: &mut StudioApp| {
                            s.run_on_press = !s.run_on_press;
                            s.save_settings()
                        })
                        .key("settings-run-on-press")
                        .label("Run Vary and Upscale on press"),
                    ),
            )
            .child(
                row()
                    .key("settings-demo-switch")
                    .role("switch")
                    .checked(s.demo_mode)
                    .label("Demo workspace")
                    .w_full()
                    .padding(8.0)
                    .gap(10.0)
                    .radius(4.0)
                    .fill(p.canvas)
                    .border(1.0, p.line)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("Demo workspace").font(Type::LABEL).color(p.ink))
                            .child(
                                text("Simulate runs and preview frames without a ComfyUI server.")
                                    .font(Type::SMALL)
                                    .color(p.muted)
                                    .wrap(),
                            ),
                    )
                    .child(ui::switch(s.demo_mode, false, t, |s: &mut StudioApp| {
                        if s.demo_mode {
                            s.leave_demo();
                        } else {
                            s.enter_demo();
                        }
                    })),
            );

        let body = if Platform::current().is_some() {
            body.child(desktop_updates(s, t))
        } else {
            body
        };
        // Include the notices in standalone builds as well as the source tree.
        let body = body.child(
            row()
                .w_full()
                .center_y()
                .child(text("Inter and Newsreader").font(Type::SMALL).color(p.muted))
                .child(spacer())
                .child(ui::button(
                    "Copy font licenses",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.copy_to_clipboard(concat!(
                            include_str!("../assets/fonts/Inter-OFL.txt"),
                            "\n",
                            include_str!("../assets/fonts/OFL-Newsreader.txt"),
                        ).into());
                        s.push_toast(crate::state::NoticeTone::Success, "Font licenses copied", None);
                    },
                )),
        );
        mount_framed_dialog(
            "settings-sheet",
            "Studio preferences",
            480.0,
            Some(560.0),
            t,
            |s| s.settings_open = false,
            el_scroll("settings-scroll", body),
            layer,
        );
    }

    // 4. Shortcut Sheet (?)
    if s.shortcut_sheet_open {
        let mut groups: Vec<(&'static str, Vec<&crate::shortcuts::ShortcutDef>)> = Vec::new();
        for def in crate::shortcuts::all_shortcuts() {
            if let Some((_, list)) = groups.iter_mut().find(|(g, _)| *g == def.group) {
                list.push(def);
            } else {
                groups.push((def.group, vec![def]));
            }
        }

        let mut sheet = col().w_full().gap(10.0).px(16.0).pb(16.0);
        for (group, defs) in groups {
            let mut section = col().w_full().gap(4.0).child(ui::section_label(group, t));
            for def in defs {
                section = section.child(
                    row()
                        .w_full()
                        .py(3.0)
                        .center_y()
                        .child(
                            text(def.label)
                                .font(Type::SMALL)
                                .color(p.ink)
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(ui::keycap(def.chord, t)),
                );
            }
            sheet = sheet.child(section);
        }

        mount_framed_dialog(
            "shortcut-sheet",
            "Keyboard shortcuts",
            400.0,
            Some(480.0),
            t,
            |s| s.shortcut_sheet_open = false,
            el_scroll("shortcut-sheet-scroll", sheet),
            layer,
        );
    }

    // 5. Delete confirmation
    if let Some(rid) = s.delete_confirm_id.clone() {
        let (title, filename) = s
            .results
            .iter()
            .find(|r| r.id == rid)
            .map(|r| (r.title.clone(), r.asset.filename.clone()))
            .unwrap_or_else(|| ("This image".to_string(), String::new()));

        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(text(title).font(Type::LABEL).color(p.ink).wrap())
                    .child(text(filename).font(Type::NUM).color(p.faint)),
            )
            .child(
                text("Deleting removes the file from the server. This cannot be undone.")
                    .font(Type::SMALL)
                    .color(p.muted)
                    .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .pt(4.0)
                    .child(spacer())
                    .child(ui::button(
                        "Cancel",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| s.delete_confirm_id = None,
                    ))
                    .child(
                        ui::button(
                            "Delete",
                            ButtonVariant::Danger,
                            ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| s.delete_result(&rid),
                        )
                        .key("confirm-delete-btn"),
                    ),
            );

        mount_framed_dialog(
            "delete-confirm",
            "Delete this image?",
            400.0,
            None,
            t,
            |s| s.delete_confirm_id = None,
            body,
            layer,
        );
    }

    // 6. Rename tab
    if let Some(wid) = s.rename_tab_id.clone() {
        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(
                TextInput::new(&s.rename_tab_input)
                    .label("Workflow name")
                    .placeholder("Workflow name")
                    .width(None)
                    .on_edit(|s: &mut StudioApp| &mut s.rename_tab_input)
                    .build(k)
                    .key("rename-tab-input"),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .pt(4.0)
                    .child(spacer())
                    .child(ui::button(
                        "Cancel",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| s.rename_tab_id = None,
                    ))
                    .child(
                        ui::button(
                            "Rename",
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
                            false,
                            t,
                            move |s: &mut StudioApp| {
                                let name = s.rename_tab_input.text.clone();
                                s.rename_tab(&wid, name);
                            },
                        )
                        .key("confirm-rename-btn"),
                    ),
            );

        mount_framed_dialog(
            "rename-tab",
            "Rename workflow",
            400.0,
            None,
            t,
            |s| s.rename_tab_id = None,
            body,
            layer,
        );
    }

    // 7. Service stop/restart confirmation when runs are queued
    if let Some(action) = s.service_confirm_action {
        let verb = if action == "stop" { "Stop" } else { "Restart" };
        let queued = s.queue.len();
        let summary = format!(
            "{queued} queued {} will be interrupted if you {} ComfyUI now.",
            if queued == 1 { "run" } else { "runs" },
            action
        );
        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(text(summary).font(Type::SMALL).color(p.muted).wrap())
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .pt(4.0)
                    .child(spacer())
                    .child(ui::button(
                        "Cancel",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        false,
                        t,
                        |s: &mut StudioApp| s.service_confirm_action = None,
                    ))
                    .child(
                        ui::button(
                            &format!("{verb} ComfyUI"),
                            ButtonVariant::Danger,
                            ButtonSize::Sm,
                            false,
                            t,
                            |s: &mut StudioApp| s.confirm_service_action(),
                        )
                        .key("confirm-service-btn"),
                    ),
            );

        mount_framed_dialog(
            "service-confirm",
            if action == "stop" {
                "Stop ComfyUI?"
            } else {
                "Restart ComfyUI?"
            },
            420.0,
            None,
            t,
            |s| s.service_confirm_action = None,
            body,
            layer,
        );
    }
}

fn desktop_updates(s: &StudioApp, t: &StudioTheme) -> El {
    let installed = updates::installed_build();
    let status = &s.update_status;
    let version = if installed == 0 {
        format!("Version {}", updates::VERSION)
    } else {
        format!("Version {} (build {installed})", updates::VERSION)
    };
    let unavailable = s.updates_unavailable_reason();
    let message = unavailable.map_or_else(|| status.message(), String::from);
    let mut section = col()
        .key("desktop-updates")
        .w_full()
        .gap(6.0)
        .child(ui::section_label("Desktop updates", t))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(version)
                        .key("updates-version")
                        .font(Type::LABEL)
                        .color(t.p.ink),
                )
                .child(spacer())
                .child(
                    text(updates::last_checked_label(
                        s.update_last_checked,
                        &chrono::Local::now(),
                    ))
                    .key("updates-last-checked")
                    .font(Type::SMALL)
                    .color(t.p.muted),
                ),
        )
        .child(
            text(message)
                .key("updates-status")
                .w_full()
                .font(Type::SMALL)
                .color(t.p.muted)
                .wrap()
                .max_lines(2),
        );
    let mut actions = row().gap(6.0).pt(4.0);
    if unavailable.is_none() {
        actions = actions.child(
            ui::button(
                "Check for updates",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                !status.can_check(),
                t,
                StudioApp::check_for_updates,
            )
            .key("updates-check"),
        );
    }
    if status.ready().is_some() {
        actions = actions.child(
            ui::button(
                "Restart to update",
                ButtonVariant::Primary,
                ButtonSize::Sm,
                false,
                t,
                StudioApp::install_update,
            )
            .key("updates-restart"),
        );
    }
    section = section.child(actions);
    section
}

/// The corner prompt for a downloaded, verified update: "Build 46 is ready", with
/// Restart to update and Later. It stays until one is pressed.
pub fn update_prompt(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    let (build, installing) = s.update_prompt()?;
    let p = &t.p;
    let title = if installing {
        format!("Installing build {build}…")
    } else {
        format!("Build {build} is ready")
    };
    let mut card = col()
        .key("update-ready")
        .role("status")
        .label(title.clone())
        .w(300.0)
        .padding(12.0)
        .gap(10.0)
        .radius(StudioTheme::R_MD)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(
                    row()
                        .size(28.0, 28.0)
                        .center()
                        .radius(14.0)
                        .fill(p.accent_bg)
                        .child(icon(&icons::ARROW_UP, 15.0).color(p.accent_text)),
                )
                .child(text(title).font(Type::LABEL).color(p.ink)),
        );
    if !installing {
        card = card.child(
            row()
                .w_full()
                .gap(6.0)
                .child(spacer())
                .child(
                    ui::button(
                        "Later",
                        ButtonVariant::Ghost,
                        ButtonSize::Sm,
                        false,
                        t,
                        StudioApp::dismiss_update_prompt,
                    )
                    .key("update-later"),
                )
                .child(
                    ui::button(
                        "Restart to update",
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                        false,
                        t,
                        StudioApp::install_update,
                    )
                    .key("update-restart"),
                ),
        );
    }
    Some(t.floating(card))
}

fn mount_framed_dialog(
    key: &'static str,
    title: &'static str,
    width: f32,
    height: Option<f32>,
    t: &StudioTheme,
    on_close: fn(&mut StudioApp),
    body: El,
    layer: &mut Vec<El>,
) {
    let p = &t.p;
    let scrim = Color {
        a: if t.dark { 0.62 } else { 0.36 },
        ..p.shadow
    };

    let header = row()
        .w_full()
        .px(16.0)
        .pt(14.0)
        .pb(10.0)
        .center_y()
        .child(text(title).font(Type::HEADING).color(p.ink))
        .child(spacer())
        .child(
            row()
                .role("button")
                .label("Close")
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .hover(p.ink.alpha(0.07))
                .cursor(Cursor::Pointer)
                .on_press(on_close)
                .child(icon(&icons::CLOSE, 14.0).color(p.muted)),
        );

    let mut card = col()
        .key(key)
        .w(width)
        .max_w(width)
        .radius(StudioTheme::R_MD)
        .fill(p.raised)
        .clip_rounded(StudioTheme::R_MD)
        .on_press(|_: &mut StudioApp| {})
        .child(header)
        .child(body);
    if let Some(h) = height {
        card = card.h(h);
    }
    // A short window caps the card, and a scrolling body takes the rest. The
    // cap leaves 24 pt of scrim above and below the card.
    if let Some(window_h) = rune::memo::window_layout_with("kit-root", |[_, _, _, h]| h) {
        card = card.max_h((window_h - 48.0).max(160.0));
    }

    let modal = el()
        .key(format!("{key}-scrim"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(scrim)
        .center()
        // Modal itself, so it stacks above a modal it opened over (the full screen viewer's
        // Delete) and takes the presses that modal would otherwise hold back as outside it.
        .modal(false, on_close)
        .on_press(on_close)
        .child(card.border(1.0, p.line).box_shadow(t.large_shadow()));

    layer.push(modal);
}

fn el_scroll(key: &str, child: El) -> El {
    ui::scroll_viewport(key, child)
}
