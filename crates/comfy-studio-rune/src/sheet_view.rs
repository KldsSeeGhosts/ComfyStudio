use crate::illustration::{BASE, HINTS, KEYS, LABELS};
use crate::state::{StudioApp, TagField};
use crate::theme::{StudioTheme, Type};
use crate::ui::{self, ButtonSize::Sm, ButtonVariant::Ghost};
use crate::{composer, icons};
use rune::{Cursor, El, Key, ScrollSpec, TxHandler, col, el, icon, row, spacer, text};

static BOW: rune::Icon = rune::Icon {
    name: "bow",
    view: 32.,
    body: r#"<g fill="currentColor"><path d="M14 14C3 2 0 8 2 17Q3 22 14 16L8 26L12 25L14 28L16 18L18 28L20 25L24 26L18 16Q29 22 30 17C32 8 29 2 18 14L19 17Q30 21 28 10Q26 6 18 15H14Q6 6 4 10Q2 21 13 17Z" fill-rule="evenodd"/><circle cx="16" cy="15" r="3.1"/></g>"#,
};

pub fn heading(t: &StudioTheme, width: f32) -> El {
    let mut header = row()
        .w_full()
        .center_y()
        .gap(7.)
        .px(16.)
        .pt(12.)
        .child(icon(&BOW, 26.).color(t.p.accent_text).a11y_hidden())
        .child(text("Illustration").font(Type::TITLE).color(t.p.ink))
        .child(spacer());
    if width >= 430. {
        header = header.child(
            ui::button_icon(
                &icons::LAYERS,
                "Library",
                Ghost,
                Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    s.panel_details = false;
                    s.sheet.full = false;
                    s.sheet.reconcile(&s.prompt_edit.text);
                    s.sheet.browse(0);
                },
            )
            .key("sheet-library"),
        );
    }
    header
        .child(
            ui::button_icon(
                &icons::IMAGE,
                "Load PNG",
                Ghost,
                Sm,
                false,
                t,
                TxHandler::any(StudioApp::pick_png_settings),
            )
            .key("sheet-load-png")
            .help("Open the ComfyUI settings from a PNG in a new workflow tab"),
        )
        .child(
            ui::icon_button(
                &icons::MINIMIZE,
                "Switch to compact prompt",
                false,
                false,
                t,
                |s: &mut StudioApp| s.show_sheet(false),
            )
            .key("sheet-compact"),
        )
}

pub fn open_button(t: &StudioTheme) -> El {
    ui::button_icon(
        &icons::GRID,
        "Fields",
        Ghost,
        Sm,
        false,
        t,
        |s: &mut StudioApp| s.show_sheet(true),
    )
    .key("open-fields")
    .help("Compose an illustration with subject and scene fields")
}

fn input(s: &StudioApp, t: &StudioTheme, i: usize) -> El {
    let edit = &s.sheet.edits[i];
    let base = i == BASE;
    let label = if base { "Base prompt" } else { LABELS[i] };
    let key = if base {
        "positive-prompt-field".to_string()
    } else {
        format!("field-{}", KEYS[i])
    };
    let input = rune::text_input(edit, Type::BODY)
        .w_full()
        .color(t.p.ink)
        .placeholder(
            if base {
                "Extra tags for every take"
            } else {
                HINTS[i]
            },
            t.p.faint,
        )
        .caret(t.p.accent_text, t.kit.selection())
        .on_edit(move |s: &mut StudioApp| &mut s.sheet.edits[i])
        .on_input_change(move |s: &mut StudioApp, _| s.edit_field(i))
        .on_input_paste(|s: &mut StudioApp, content, _| s.paste_images(content))
        .on_input_key(move |s: &mut StudioApp, ev, tx| {
            if composer::field_escape(s, ev, tx) {
                return true;
            }
            if let Some(handled) = composer::tag_keys(s, ev, tx) {
                return handled;
            }
            if composer::run_keys(s, ev) || composer::workflow_step_keys(s, ev) {
                return true;
            }
            if base && ev.mods.alt && matches!(ev.key, Key::Up | Key::Down) {
                s.step_prompt_history(if ev.key == Key::Up { -1 } else { 1 });
                s.sheet.reconcile(&s.prompt_edit.text);
                return true;
            }
            if (ev.mods.cmd || ev.mods.ctrl) && matches!(ev.key, Key::Up | Key::Down) {
                let delta = if ev.key == Key::Up { 0.1 } else { -0.1 };
                let edit = &mut s.sheet.edits[i];
                let (value, caret) = comfy_core::tags::adjust_prompt_weight(
                    &edit.text,
                    edit.focus.min(edit.text.len()),
                    delta,
                );
                edit.replace_text_recorded(value);
                edit.focus = caret;
                edit.anchor = caret;
                s.edit_field(i);
                return true;
            }
            false
        })
        .label(label)
        .key(key);
    let edge = if edit.focused {
        t.p.accent_text
    } else if !base && s.sheet.random[i] {
        t.p.satin
    } else {
        t.p.line
    };
    el().w_full()
        .min_w(0.)
        .radius(11.)
        .fill(t.p.raised)
        .border(1., edge)
        .px(10.)
        .py(7.)
        .child(rune::auto_grow(input, if base { 1 } else { 2 }, 5))
}

fn field(s: &StudioApp, t: &StudioTheme, i: usize, compact: bool) -> El {
    let sheet = &s.sheet;
    let random = sheet.random[i];
    let selected = sheet
        .assets(i)
        .find(|(_, tags)| **tags == sheet.edits[i].text);
    let caption = if random {
        "Random"
    } else if let Some((name, _)) = selected {
        name
    } else {
        "Assets"
    };
    let has_assets = sheet.assets(i).next().is_some();
    let color = if random { t.p.accent_text } else { t.p.muted };
    let mut select = row()
        .key(format!("assets-{}", KEYS[i]))
        .role("button")
        .label(format!("{} assets", LABELS[i]))
        .help(format!("Choose a {} preset", KEYS[i]))
        .center_y()
        .h(24.)
        .px(7.)
        .gap(3.)
        .min_w(0.)
        .radius(8.)
        .fill(if random { t.p.accent_bg } else { t.p.lilac })
        .hover(t.p.press)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 1., t.p.accent_text)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut StudioApp| {
            composer::toggle_chip_at(s, "asset", Some(&format!("assets-{}", KEYS[i])))
        })
        .max_w(if compact { 32. } else { 98. });
    if compact {
        select = select.child(icon(&icons::LAYERS, 14.).color(color));
    } else {
        select = select
            .child(
                text(caption.to_owned())
                    .font(Type::SMALL)
                    .color(color)
                    .min_w(0.)
                    .truncate(),
            )
            .child(icon(&icons::CHEVRON_DOWN, 11.).color(color));
    }
    let hint = if !has_assets {
        "Load a library with assets for this field"
    } else if random {
        "Keep this choice for every take"
    } else {
        "Pick a new asset for every take"
    };
    let mut shuffle = row()
        .key(format!("random-{}", KEYS[i]))
        .role("switch")
        .label(format!("Random {}", KEYS[i]))
        .checked(random)
        .help(hint)
        .size(24., 24.)
        .radius(8.)
        .center()
        .fill(if random {
            t.p.accent
        } else {
            rune::Color::TRANSPARENT
        })
        .child(icon(&icons::SEED, 15.).color(if random { t.p.on_accent } else { t.p.muted }));
    shuffle = if has_assets {
        shuffle
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 1., t.p.accent_text)
            .cursor(Cursor::Pointer)
            .hover(if random { t.p.accent_hover } else { t.p.hover })
            .on_press(move |s: &mut StudioApp| s.toggle_random(i))
    } else {
        shuffle.disabled(true).opacity(0.4)
    };
    col()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(4.)
                .child(text(LABELS[i]).font(Type::LABEL).color(t.p.ink))
                .child(spacer())
                .child(select)
                .child(shuffle),
        )
        .child(input(s, t, i))
}

pub fn fields(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let mut title = row()
        .w_full()
        .center_y()
        .child(text("Base prompt").font(Type::LABEL).color(t.p.ink))
        .child(spacer());
    if let Some(new) = composer::new_prompt_button(s, t) {
        title = title.child(new);
    }
    let mut form = col().key("prompt-composer").w_full().gap(9.).child(
        col()
            .key("sheet-base")
            .w_full()
            .gap(4.)
            .child(title)
            .child(input(s, t, BASE)),
    );
    let focused = s.tag_field();
    let suggestions = s.current_tag_suggestions();
    if focused == Some(TagField::Field(BASE)) && !suggestions.is_empty() {
        form = form.child(composer::tag_row(s, t, &suggestions));
    }
    let cols = if width >= 348. { 2 } else { 1 };
    for start in (0..BASE).step_by(cols) {
        if KEYS[start] == "action" {
            form = form.child(
                row()
                    .w_full()
                    .key("scene-heading")
                    .center_y()
                    .gap(10.)
                    .pt(5.)
                    .child(text("Scene").font(Type::HEADING).color(t.p.ink))
                    .child(el().grow(1.).h(1.).fill(t.p.satin)),
            );
        }
        let range = start..(start + cols).min(BASE);
        let mut fields = row()
            .key(format!("sheet-row-{start}"))
            .w_full()
            .gap(12.)
            .items_start();
        for i in range.clone() {
            fields = fields.child(
                el().key(format!("sheet-cell-{i}"))
                    .w(0.)
                    .grow(1.)
                    .min_w(0.)
                    .child(field(s, t, i, cols == 2 && width < 448.)),
            );
        }
        form = form.child(fields);
        if matches!(focused, Some(TagField::Field(i)) if range.contains(&i))
            && !suggestions.is_empty()
        {
            form = form.child(composer::tag_row(s, t, &suggestions));
        }
    }
    form
}

pub fn picker(s: &StudioApp, t: &StudioTheme, i: usize) -> El {
    let sheet = &s.sheet;
    let mut tabs = row().w_full().gap(4.).flex_wrap();
    for (j, label) in LABELS.iter().enumerate() {
        tabs = tabs.child(
            ui::button(label, Ghost, Sm, false, t, move |s: &mut StudioApp| {
                s.sheet.browse(j)
            })
            .fill(if j == i {
                t.p.accent_bg
            } else {
                rune::Color::TRANSPARENT
            })
            .key(format!("library-{}", KEYS[j])),
        );
    }
    let search = rune::text_input(&sheet.search, Type::BODY)
        .w_full()
        .key("library-search")
        .label("Search assets")
        .placeholder("Search names or tags", t.p.faint)
        .color(t.p.ink)
        .caret(t.p.accent_text, t.kit.selection())
        .on_edit(|s: &mut StudioApp| &mut s.sheet.search)
        .on_input_change(|s: &mut StudioApp, _| s.sheet.library_limit = 100)
        .on_input_key(|s: &mut StudioApp, ev, _| {
            if ev.key == Key::Escape {
                s.sheet.picker = None;
                return true;
            }
            false
        });
    let query = sheet.search.text.to_lowercase();
    let mut list = col()
        .key(format!("library-list-{i}"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .gap(8.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let mut count = 0;
    for (name, tags) in sheet.assets(i).filter(|(name, tags)| {
        name.to_lowercase().contains(&query) || tags.to_lowercase().contains(&query)
    }) {
        if count == sheet.library_limit {
            list = list.child(
                ui::button("Show more", Ghost, Sm, false, t, |s: &mut StudioApp| {
                    s.sheet.library_limit += 100;
                })
                .key("library-more"),
            );
            break;
        }
        let value = tags.clone();
        let active = tags == &sheet.edits[i].text;
        list = list.child(
            col()
                .w_full()
                .key(format!("asset-{i}-{count}"))
                .role("button")
                .label(name.clone())
                .gap(4.)
                .padding(12.)
                .radius(12.)
                .fill(if active { t.p.accent_bg } else { t.p.raised })
                .border(1., if active { t.p.satin } else { t.p.line })
                .hover(t.p.lilac)
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 1., t.p.accent_text)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut StudioApp| s.choose_asset(i, value.clone()))
                .child(
                    text(name.clone())
                        .font(Type::HEADING)
                        .color(t.p.ink)
                        .truncate(),
                )
                .child(text(tags.clone()).font(Type::BODY).color(t.p.muted).wrap()),
        );
        count += 1;
    }
    if count == 0 {
        list = list.child(text("No matching assets").font(Type::BODY).color(t.p.muted));
    }
    let mut files = row()
        .w_full()
        .gap(4.)
        .flex_wrap()
        .child(
            ui::button(
                "Open JSON",
                Ghost,
                Sm,
                false,
                t,
                TxHandler::any(StudioApp::pick_library),
            )
            .key("library-open"),
        )
        .child(
            ui::button(
                "Save a copy",
                Ghost,
                Sm,
                false,
                t,
                TxHandler::any(StudioApp::export_library),
            )
            .key("library-copy"),
        );
    if sheet.path.is_some() {
        files = files
            .child(
                ui::button("Reload", Ghost, Sm, false, t, |s: &mut StudioApp| {
                    s.load_library(s.sheet.path.clone())
                })
                .key("library-reload"),
            )
            .child(ui::button(
                "Use starters",
                Ghost,
                Sm,
                false,
                t,
                |s: &mut StudioApp| s.load_library(None),
            ));
    }
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(16.)
        .pb(12.)
        .gap(10.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("Asset library").font(Type::HEADING).color(t.p.ink))
                .child(spacer())
                .child(ui::button(
                    "Clear field",
                    Ghost,
                    Sm,
                    false,
                    t,
                    move |s: &mut StudioApp| s.choose_asset(i, String::new()),
                ))
                .child(
                    ui::icon_button(
                        &icons::CLOSE,
                        "Back to prompt",
                        false,
                        false,
                        t,
                        |s: &mut StudioApp| s.sheet.picker = None,
                    )
                    .key("library-close"),
                ),
        )
        .child(tabs)
        .child(
            el().w_full()
                .padding(9.)
                .radius(10.)
                .fill(t.p.raised)
                .border(
                    1.,
                    if sheet.search.focused {
                        t.p.accent_text
                    } else {
                        t.p.line
                    },
                )
                .child(search),
        )
        .child(list)
        .child(
            text(
                sheet
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Starter library".into()),
            )
            .font(Type::SMALL)
            .color(t.p.muted)
            .truncate(),
        )
        .child(files)
}

pub fn asset_menu(s: &StudioApp, t: &StudioTheme, anchor: &str) -> Option<El> {
    let field = anchor.strip_prefix("assets-")?;
    let i = KEYS.iter().position(|key| *key == field)?;
    let mut menu = col()
        .w(224.)
        .gap(3.)
        .child(
            ui::button_icon(
                &icons::SEARCH,
                "Browse library",
                Ghost,
                Sm,
                false,
                t,
                move |s: &mut StudioApp| {
                    s.open_chip = None;
                    s.sheet.browse(i);
                },
            )
            .key("browse-assets")
            .focusable(true)
            .press_on_return(),
        )
        .child(el().w_full().h(1.).fill(t.p.line));
    if s.sheet.assets(i).next().is_some() {
        menu = menu.child(
            ui::menu_row(
                "Random",
                "Each take",
                s.sheet.random[i],
                t,
                move |s: &mut StudioApp| {
                    s.open_chip = None;
                    s.toggle_random(i);
                },
            )
            .key("asset-random"),
        );
    }
    for (index, (name, tags)) in s.sheet.assets(i).take(8).enumerate() {
        let value = tags.clone();
        let active = !s.sheet.random[i] && tags == &s.sheet.edits[i].text;
        menu = menu.child(
            ui::menu_row(name, "", active, t, move |s: &mut StudioApp| {
                s.choose_asset(i, value.clone())
            })
            .key(format!("asset-option-{index}"))
            .help(tags.clone()),
        );
    }
    menu = menu.child(
        ui::button(
            "Clear field",
            Ghost,
            Sm,
            false,
            t,
            move |s: &mut StudioApp| s.choose_asset(i, String::new()),
        )
        .key("asset-clear"),
    );
    Some(menu)
}
