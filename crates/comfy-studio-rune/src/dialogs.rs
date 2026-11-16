use crate::icons;
use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::theme::{AppearanceMode, StudioTheme};
use comfy_core::tags::TagStyle;
use comfy_core::types::PreviewMethod;
use rune::{El, ScrollSpec, col, row, scene_clock, spacer, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, SegmentedControl, Switch, TextInput,
};

pub fn mount_dialogs(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) {
    let k = &t.kit;

    // 1. Command Palette (⌘K)
    if s.palette_open {
        let query = s.palette_search.text.trim().to_ascii_lowercase();
        let commands: Vec<(&str, &str, &str, Box<dyn Fn(&mut StudioApp)>)> = vec![
            (
                "Generate / Simulate run",
                "Actions",
                "⌘↵",
                Box::new(|s| s.generate(scene_clock().now)),
            ),
            (
                "Switch to Studio App Mode",
                "Workspace",
                "⌘1",
                Box::new(|s| {
                    s.page = Page::Studio;
                    s.workspace_mode = WorkspaceMode::App;
                }),
            ),
            (
                "Switch to Interactive Node Graph",
                "Workspace",
                "⌘G",
                Box::new(|s| {
                    s.page = Page::Studio;
                    s.workspace_mode = WorkspaceMode::Graph;
                }),
            ),
            (
                "Open Gallery",
                "Navigation",
                "⌘2",
                Box::new(|s| s.page = Page::Gallery),
            ),
            (
                "Open Workflows & Templates",
                "Navigation",
                "⌘3",
                Box::new(|s| s.page = Page::Workflows),
            ),
            (
                "Open Manager, Models & Snapshots",
                "Navigation",
                "⌘4",
                Box::new(|s| s.page = Page::Manager),
            ),
            (
                "Open Server & Launch Control",
                "Navigation",
                "⌘5",
                Box::new(|s| s.page = Page::Server),
            ),
            (
                "New Workflow Tab",
                "Workspace",
                "⌘T",
                Box::new(|s| s.new_workflow_tab()),
            ),
            (
                "Save Recipe / Workflow",
                "Actions",
                "⌘S",
                Box::new(|s| s.save_dialog_open = true),
            ),
        ];

        let mut results_col = col().w_full().gap(4.0).px(16.0).pb(16.0);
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
                    .label(label)
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(k.radius.md)
                    .hover(k.c.hover)
                    .center_y()
                    .on_press(move |s: &mut StudioApp| {
                        s.palette_open = false;
                        action(s);
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .child(text(label).font(k.ty.ui_medium).color(k.c.text_base))
                            .child(text(group).font(k.ty.small).color(k.c.text_faint)),
                    )
                    .child(text(keybind).font(k.ty.small_medium).color(k.c.text_muted)),
            );
        }

        let body = col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .gap(10.0)
            .child(
                row().w_full().px(16.0).child(
                    TextInput::new(&s.palette_search)
                        .leading_icon(&icons::SEARCH)
                        .placeholder("Type a command, workflow, or view…")
                        .width(None)
                        .on_edit(|s: &mut StudioApp| &mut s.palette_search)
                        .build(k)
                        .key("palette-input"),
                ),
            )
            .child(
                el_scroll("palette-scroll", results_col),
            );

        Dialog::new("command-palette", "Commands & Workflows")
            .open(true)
            .width(520.0)
            .on_close(|s: &mut StudioApp| s.palette_open = false)
            .child(body)
            .build(k, layer);
    }

    // 2. Save Dialog (⌘S)
    if s.save_dialog_open {
        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(
                text("Saves prompt values, pinned controls, and bypassed LoRAs to comfy-studio/recipes without overwriting existing files.")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .child(
                TextInput::new(&s.save_name_edit)
                    .label("Recipe name")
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
                    .child(spacer())
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Regular)
                            .on_press(|s: &mut StudioApp| s.save_dialog_open = false)
                            .build(k),
                    )
                    .child(
                        Button::new("Save Recipe")
                            .variant(ButtonVariant::Contrast)
                            .control_size(ControlSize::Regular)
                            .on_press(|s: &mut StudioApp| s.save_recipe_to_server_or_local())
                            .build(k)
                            .key("confirm-save-btn"),
                    ),
            );

        Dialog::new("save-dialog", "Save Workflow Recipe")
            .open(true)
            .fit()
            .width(440.0)
            .on_close(|s: &mut StudioApp| s.save_dialog_open = false)
            .child(body)
            .build(k, layer);
    }

    // 3. Settings Sheet (⌘,)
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
                    .child(text("Appearance").font(k.ty.small_medium).color(k.c.text_muted))
                    .child(
                        SegmentedControl::new(&["Match System", "Light", "Dark"], Some(app_idx))
                            .label("Appearance")
                            .width(None)
                            .on_pick(|s: &mut StudioApp, idx, _| {
                                s.appearance = match idx {
                                    0 => AppearanceMode::System,
                                    1 => AppearanceMode::Light,
                                    _ => AppearanceMode::Dark,
                                };
                            })
                            .build(k),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(text("Live Preview Decoder").font(k.ty.small_medium).color(k.c.text_muted))
                    .child(
                        SegmentedControl::new(&["Auto", "TAESD", "Latent2RGB", "Off"], Some(prev_idx))
                            .label("Preview decoder")
                            .width(None)
                            .on_pick(|s: &mut StudioApp, idx, _| {
                                s.preview_method = match idx {
                                    0 => PreviewMethod::Auto,
                                    1 => PreviewMethod::Taesd,
                                    2 => PreviewMethod::Latent2rgb,
                                    _ => PreviewMethod::None,
                                };
                            })
                            .build(k),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(text("Danbooru Tag Insertion Style").font(k.ty.small_medium).color(k.c.text_muted))
                    .child(
                        SegmentedControl::new(&["Spaces (long hair)", "Underscores (long_hair)"], Some(tag_idx))
                            .label("Tag style")
                            .width(None)
                            .on_pick(|s: &mut StudioApp, idx, _| {
                                s.tag_style = if idx == 0 {
                                    TagStyle::Spaces
                                } else {
                                    TagStyle::Underscores
                                };
                            })
                            .build(k),
                    ),
            )
            .child(
                Switch::new(s.demo_mode)
                    .label("Simulated Demo Workspace (no server needed)")
                    .on_toggle(|s: &mut StudioApp| s.demo_mode = !s.demo_mode)
                    .build(k),
            );

        Dialog::new("settings-sheet", "Studio Preferences")
            .open(true)
            .fit()
            .width(480.0)
            .on_close(|s: &mut StudioApp| s.settings_open = false)
            .child(body)
            .build(k, layer);
    }
}

fn el_scroll(key: &str, child: El) -> El {
    rune::el()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(child)
}
