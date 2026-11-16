use crate::icons;
use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::theme::{AppearanceMode, StudioTheme, Type};
use comfy_core::tags::TagStyle;
use comfy_core::types::PreviewMethod;
use rune::{Color, Cursor, El, ScrollSpec, col, el, icon, row, scene_clock, spacer, text};
use rune_kit::TextInput;

pub fn mount_dialogs(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) {
    let k = &t.kit;
    let p = &t.p;

    // 1. Command Palette (Cmd+K)
    if s.palette_open {
        let query = s.palette_search.text.trim().to_ascii_lowercase();
        let commands: Vec<(&str, &str, &str, Box<dyn Fn(&mut StudioApp)>)> = vec![
            (
                "Generate",
                "Actions",
                "⌘↵",
                Box::new(|s| s.generate(scene_clock().now)),
            ),
            (
                "Switch to Studio app mode",
                "Workspace",
                "⌘1",
                Box::new(|s| {
                    s.page = Page::Studio;
                    s.workspace_mode = WorkspaceMode::App;
                }),
            ),
            (
                "Switch to node graph",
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
                "Open Workflows",
                "Navigation",
                "⌘3",
                Box::new(|s| s.page = Page::Workflows),
            ),
            (
                if s.demo_mode {
                    "Open Manager"
                } else {
                    "Open Models"
                },
                "Navigation",
                "⌘4",
                Box::new(|s| s.page = Page::Manager),
            ),
            (
                "Open Server",
                "Navigation",
                "⌘5",
                Box::new(|s| s.page = Page::Server),
            ),
            (
                "New workflow tab",
                "Workspace",
                "⌘T",
                Box::new(|s| s.new_workflow_tab()),
            ),
            (
                "Save recipe or workflow",
                "Actions",
                "⌘S",
                Box::new(|s| s.save_dialog_open = true),
            ),
        ];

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
                    .label(label)
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(4.0)
                    .hover(p.coral_bg)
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
                    .child(keycap(keybind, t)),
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
        let body = col()
            .w_full()
            .px(16.0)
            .pb(16.0)
            .gap(12.0)
            .child(
                text("Saves prompt values, pinned controls, and bypassed LoRAs to comfy-studio/recipes without overwriting existing files.")
                    .font(Type::SMALL)
                    .color(p.muted)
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
                    .pt(4.0)
                    .child(spacer())
                    .child(pixel_button(
                        "Cancel",
                        false,
                        t,
                        |s: &mut StudioApp| s.save_dialog_open = false,
                    ))
                    .child(
                        pixel_button(
                            "Save recipe",
                            true,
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
                    .child(text("APPEARANCE").font(Type::PX_LABEL).color(p.muted))
                    .child(pixel_segmented(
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
                    .child(
                        text("LIVE PREVIEW DECODER")
                            .font(Type::PX_LABEL)
                            .color(p.muted),
                    )
                    .child(pixel_segmented(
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
                    .child(
                        text("TAG INSERTION STYLE")
                            .font(Type::PX_LABEL)
                            .color(p.muted),
                    )
                    .child(pixel_segmented(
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
                pixel_switch_row(
                    "settings-demo-switch",
                    s.demo_mode,
                    "Demo workspace",
                    Some("Simulate runs and preview frames without a ComfyUI server."),
                    t,
                    |s: &mut StudioApp| {
                        if s.demo_mode {
                            s.leave_demo();
                        } else {
                            s.enter_demo();
                        }
                    },
                ),
            );

        mount_framed_dialog(
            "settings-sheet",
            "Studio preferences",
            480.0,
            None,
            t,
            |s| s.settings_open = false,
            body,
            layer,
        );
    }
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
                .size(26.0, 26.0)
                .radius(4.0)
                .center()
                .hover(p.line)
                .cursor(Cursor::Pointer)
                .on_press(on_close)
                .child(icon(&icons::CLOSE, 14.0).color(p.muted)),
        );

    let mut card = col()
        .key(key)
        .w(width)
        .max_w(width)
        .radius(6.0)
        .fill(p.card)
        .on_press(|_: &mut StudioApp| {})
        .child(header)
        .child(body);
    if let Some(h) = height {
        card = card.h(h);
    }

    let modal = el()
        .key(format!("{key}-scrim"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(scrim)
        .center()
        .on_press(on_close)
        .child(t.framed(card));

    layer.push(modal);
}

pub fn keycap(label: &str, t: &StudioTheme) -> El {
    let p = &t.p;
    t.outlined(
        row()
            .px(6.0)
            .py(2.0)
            .radius(4.0)
            .fill(p.panel)
            .center()
            .child(text(label).font(Type::PX).color(p.muted)),
    )
}

pub fn pixel_button(
    label: &str,
    primary: bool,
    t: &StudioTheme,
    on_press: fn(&mut StudioApp),
) -> El {
    let p = &t.p;
    let btn = row()
        .role("button")
        .label(label)
        .h(30.0)
        .px(12.0)
        .radius(4.0)
        .center()
        .cursor(Cursor::Pointer)
        .fill(if primary { p.coral } else { p.panel })
        .hover(if primary { p.coral } else { p.line })
        .on_press(on_press)
        .child(
            text(label)
                .font(Type::LABEL)
                .color(if primary { p.on_coral } else { p.ink }),
        );
    t.framed(btn)
}

fn pixel_segmented(
    labels: &[&'static str],
    selected: usize,
    t: &StudioTheme,
    on_pick: fn(&mut StudioApp, usize),
) -> El {
    let p = &t.p;
    let mut r = row().w_full().gap(4.0).padding(3.0).radius(4.0).fill(p.panel);
    for (idx, &lbl) in labels.iter().enumerate() {
        let active = idx == selected;
        let mut seg = row()
            .role("button")
            .label(lbl)
            .grow(1.0)
            .h(26.0)
            .px(8.0)
            .radius(4.0)
            .center()
            .cursor(Cursor::Pointer)
            .fill(if active { p.card } else { Color::TRANSPARENT })
            .hover(if active { p.card } else { p.line })
            .on_press(move |s: &mut StudioApp| on_pick(s, idx))
            .child(
                text(lbl)
                    .font(Type::SMALL)
                    .color(if active { p.ink } else { p.muted }),
            );
        if active {
            seg = seg.border(1.0, p.coral);
        }
        r = r.child(seg);
    }
    t.outlined(r)
}

pub fn pixel_switch_row(
    key: &'static str,
    on: bool,
    title: &'static str,
    description: Option<&'static str>,
    t: &StudioTheme,
    on_toggle: fn(&mut StudioApp),
) -> El {
    let p = &t.p;
    let mut track = row()
        .w(30.0)
        .h(18.0)
        .radius(4.0)
        .padding(2.0)
        .center_y()
        .fill(if on { p.coral } else { p.deep })
        .border(1.0, p.frame);
    if on {
        track = track.justify_end();
    }
    track = track.child(
        el().size(12.0, 12.0)
            .radius(2.0)
            .fill(p.card)
            .border(1.0, if on { p.on_coral } else { p.frame }),
    );

    let mut left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title).font(Type::LABEL).color(p.ink));
    if let Some(desc) = description {
        left = left.child(text(desc).font(Type::SMALL).color(p.muted).wrap());
    }

    row()
        .key(key)
        .role("switch")
        .checked(on)
        .label(title)
        .w_full()
        .padding(8.0)
        .gap(10.0)
        .radius(4.0)
        .fill(p.panel)
        .border(1.0, p.line)
        .hover(p.coral_bg)
        .cursor(Cursor::Pointer)
        .center_y()
        .on_press(on_toggle)
        .child(left)
        .child(track)
}

fn el_scroll(key: &str, child: El) -> El {
    el().key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(child)
}
