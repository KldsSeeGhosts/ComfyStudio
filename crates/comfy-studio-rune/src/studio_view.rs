use crate::pixel_icons;
use crate::scenes;
use crate::state::{ActiveRunPhase, Page, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::viewer::open_fullscreen_viewer;
use comfy_core::tags::{category_name, format_count};
use comfy_core::types::{Control, ControlGroup, ControlKind, OutputMode, SeedMode};
use comfy_core::workflows::{
    controls_for, is_lora_class, lora_choices, negative_prompt_text, prompt_text,
};
use rune::{
    Cursor, El, Icon, Key, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, scene_clock, spacer,
    text,
};
use rune_kit::{
    Placement, Popover, SegmentedControl, Select, SelectAppearance, TextInput, popover, scrim,
};
use serde_json::{Value, json};

pub fn build_studio_app_mode(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let now = scene_clock().now;
    let stars = scenes::starfield(t, false, now);

    let stage_and_rail = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(build_stage(s, t, now))
        .child(build_results_rail(s, t));

    let composer = build_composer_deck(s, t, layer);

    let foreground = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(stage_and_rail)
        .child(
            row()
                .w_full()
                .px(16.0)
                .pb(16.0)
                .pt(4.0)
                .center()
                .child(composer),
        );

    el().key("studio-app-mode")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.p.panel)
        .child(stars)
        .child(foreground)
}

fn build_stage(s: &StudioApp, t: &StudioTheme, now: f64) -> El {
    let live_run = match &s.run_phase {
        ActiveRunPhase::Running {
            step,
            max_steps,
            started_at,
            ..
        } => Some((*step, *max_steps, *started_at)),
        _ => None,
    };
    let is_running = live_run.is_some();

    let selected_res = s
        .selected_result_id
        .as_ref()
        .and_then(|rid| s.results.iter().find(|r| &r.id == rid))
        .or_else(|| s.results.first());

    let active_img = if is_running {
        s.live_preview_image
            .as_ref()
            .or_else(|| selected_res.and_then(|r| s.result_images.get(&r.id)))
    } else {
        selected_res.and_then(|r| s.result_images.get(&r.id))
    };

    let mut well = col()
        .key("image-well")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(160.0)
        .px(24.0)
        .pt(20.0)
        .pb(8.0)
        .center()
        .gap(12.0);

    if let Some((step, max_steps, started_at)) = live_run {
        let frac = if max_steps > 0 {
            (step as f32 / max_steps as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let elapsed = if started_at > 0.0 && now >= started_at {
            now - started_at
        } else {
            0.0
        };
        let step_label = if max_steps > 0 {
            if elapsed > 0.05 {
                format!("STEP {step} / {max_steps} \u{00b7} {elapsed:.1} S")
            } else {
                format!("STEP {step} / {max_steps}")
            }
        } else {
            "DEVELOPING".to_string()
        };

        let mut frame_inner = el()
            .w_full()
            .h_full()
            .radius(4.0)
            .clip_rounded(4.0)
            .fill(t.p.deep)
            .center();

        if let Some(img) = active_img {
            frame_inner = frame_inner.child(
                el().key("stage-artwork")
                    .w_full()
                    .h_full()
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            frame_inner = frame_inner.child(
                col()
                    .center()
                    .gap(6.0)
                    .child(icon(&pixel_icons::IMAGE, 24.0).color(t.p.coral))
                    .child(
                        text("DEVELOPING")
                            .font(Type::PX_LABEL)
                            .color(t.p.coral),
                    ),
            );
        }

        // 1 px coral scan line stepping down the frame with progress.
        let scan_overlay = col()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .a11y_hidden()
            .child(el().w_full().grow(frac.max(0.001)))
            .child(el().w_full().h(1.0).fill(t.p.coral))
            .child(el().w_full().grow((1.0 - frac).max(0.001)));

        let live_frame = el()
            .w_full()
            .grow(1.0)
            .min_h(120.0)
            .radius(6.0)
            .fill(t.p.deep)
            .border(2.0, t.p.coral)
            .box_shadow(t.hard_shadow())
            .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
            .child(frame_inner)
            .child(scan_overlay);

        let progress_row = row()
            .gap(12.0)
            .center_y()
            .child(scenes::pixel_progress_bar(
                24,
                frac,
                10.0,
                8.0,
                2.0,
                t.p.coral,
                t.p.line,
            ))
            .child(text(step_label).font(Type::PX).color(t.p.ink));

        well = well.child(live_frame).child(progress_row);
    } else if let Some(img) = active_img {
        let res = selected_res;
        let meta_text = res
            .map(|r| {
                let dims = r
                    .dimensions
                    .map(|d| format!("{}\u{00d7}{}", d.width, d.height))
                    .unwrap_or_else(|| "1024\u{00d7}1024".into());
                let dur = r
                    .duration_secs
                    .map(|d| format!(" \u{00b7} {d:.1} S"))
                    .unwrap_or_default();
                format!("{dims}{dur}")
            })
            .unwrap_or_else(|| "1024\u{00d7}1024".into());

        let selected_fav = res.is_some_and(|r| s.favorites.contains(&r.id));
        let fav_id = res.map(|r| r.id.clone());
        let reuse_prompt = res.map(|r| r.prompt.clone());

        let mut frame = el()
            .w_full()
            .grow(1.0)
            .min_h(120.0)
            .radius(6.0)
            .fill(t.p.deep)
            .border(2.0, t.p.frame)
            .box_shadow(t.hard_shadow())
            .on_hover_change(|s: &mut StudioApp, hovered, _| s.stage_hovered = hovered)
            .on_double_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx))
            .child(
                el().key("stage-artwork")
                    .w_full()
                    .h_full()
                    .radius(4.0)
                    .clip_rounded(4.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );

        // Actions sit in a row under the image (below), not over it.
        let hover_overlay = false;
        if hover_overlay {
            let meta_chip = t.outlined(
                row()
                    .key("stage-meta-chip")
                    .pin(Some(10.0), Some(10.0), None, None)
                    .px(8.0)
                    .py(4.0)
                    .radius(4.0)
                    .fill(t.p.card.alpha(0.94))
                    .child(text(meta_text).font(Type::PX).color(t.p.ink)),
            );

            let fav_btn = t
                .outlined(
                    el().key("viewer-favorite")
                        .role("button")
                        .label(if selected_fav { "Unfavorite" } else { "Favorite" })
                        .cursor(Cursor::Pointer)
                        .size(28.0, 28.0)
                        .radius(4.0)
                        .center()
                        .fill(t.p.card.alpha(0.94))
                        .child(
                            icon(
                                if selected_fav {
                                    &pixel_icons::STAR
                                } else {
                                    &pixel_icons::STAR_OFF
                                },
                                14.0,
                            )
                            .color(if selected_fav { t.p.brass } else { t.p.ink }),
                        ),
                )
                .on_press(move |s: &mut StudioApp| {
                    if let Some(ref id) = fav_id
                        && !s.favorites.remove(id)
                    {
                        s.favorites.insert(id.clone());
                    }
                });

            let reuse_btn = t
                .outlined(
                    el().key("viewer-reuse-prompt")
                        .role("button")
                        .label("Reuse prompt")
                        .cursor(Cursor::Pointer)
                        .size(28.0, 28.0)
                        .radius(4.0)
                        .center()
                        .fill(t.p.card.alpha(0.94))
                        .child(icon(&pixel_icons::COMPOSE, 14.0).color(t.p.ink)),
                )
                .on_press(move |s: &mut StudioApp| {
                    if let Some(ref p) = reuse_prompt {
                        let pos = prompt_text(p);
                        s.prompt_edit.replace_text(&pos);
                        if let Some((_, _, neg)) = negative_prompt_text(p)
                            && !neg.trim().is_empty()
                        {
                            s.negative_edit.replace_text(&neg);
                            s.show_negative = true;
                        }
                        s.sync_prompt_edits_to_workflow();
                    }
                });

            let fs_btn = t
                .outlined(
                    el().key("viewer-fullscreen-button")
                        .role("button")
                        .label("Full screen")
                        .cursor(Cursor::Pointer)
                        .size(28.0, 28.0)
                        .radius(4.0)
                        .center()
                        .fill(t.p.card.alpha(0.94))
                        .child(icon(&pixel_icons::EXPAND, 14.0).color(t.p.ink)),
                )
                .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx));

            let actions = row()
                .pin(None, Some(10.0), Some(10.0), None)
                .gap(6.0)
                .child(fav_btn)
                .child(reuse_btn)
                .child(fs_btn);

            frame = frame.child(meta_chip).child(actions);
        }

        well = well.child(frame).child(image_action_bar(s, t, res));
    } else {
        // Harbour empty state
        let greeting = if t.dark {
            "What shall we paint tonight?"
        } else {
            "What shall we paint today?"
        };
        well = well.child(
            col()
                .center()
                .gap(14.0)
                .child(scenes::harbour_banner(440.0, 168.0, t))
                .child(text(greeting).font(Type::HERO).color(t.p.ink))
                .child(
                    text("Write a prompt below and press Generate.")
                        .font(Type::BODY)
                        .color(t.p.muted),
                ),
        );
    }

    well
}

/// SwarmUI's row under the current image: what it is, then the things you do with it.
fn image_action_bar(
    s: &StudioApp,
    t: &StudioTheme,
    res: Option<&comfy_core::types::GenerationResult>,
) -> El {
    let Some(r) = res else {
        return el();
    };
    let dims = r
        .dimensions
        .map(|d| format!("{}\u{00d7}{}", d.width, d.height))
        .unwrap_or_default();
    let dur = r
        .duration_secs
        .map(|d| format!("{d:.1} S"))
        .unwrap_or_default();
    let meta = [r.workflow.to_uppercase(), dims, dur]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("  ");

    let starred = s.favorites.contains(&r.id);
    let star_id = r.id.clone();
    let reuse_params = r.prompt.clone();
    let reuse_prompt = r.prompt.clone();

    let action = |key: &str, glyph: &'static Icon, label: &str, on: bool| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .cursor(Cursor::Pointer)
            .h(28.0)
            .px(9.0)
            .gap(6.0)
            .center_y()
            .radius(4.0)
            .fill(if on { t.p.coral_bg } else { t.p.card })
            .border(1.0, if on { t.p.brass } else { t.p.frame })
            .hover(t.p.coral_bg)
            .child(icon(glyph, 12.0).color(if on { t.p.brass } else { t.p.muted }))
            .child(text(label.to_string()).font(Type::SMALL).color(t.p.ink))
    };

    row()
        .key("image-actions")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(meta).font(Type::PX).color(t.p.faint))
        .child(spacer())
        .child(
            action(
                "viewer-favorite",
                if starred { &pixel_icons::STAR } else { &pixel_icons::STAR_OFF },
                if starred { "Starred" } else { "Star" },
                starred,
            )
            .on_press(move |s: &mut StudioApp| {
                if !s.favorites.remove(&star_id) {
                    s.favorites.insert(star_id.clone());
                }
            }),
        )
        .child(
            action("viewer-reuse-prompt", &pixel_icons::COMPOSE, "Reuse prompt", false).on_press(
                move |s: &mut StudioApp| {
                    s.prompt_edit.replace_text(&prompt_text(&reuse_prompt));
                    let neg = negative_prompt_text(&reuse_prompt)
                        .map(|(_, _, n)| n)
                        .unwrap_or_default();
                    s.negative_edit.replace_text(&neg);
                    s.sync_prompt_edits_to_workflow();
                },
            ),
        )
        .child(
            action("viewer-reuse-params", &pixel_icons::RELOAD, "Reuse parameters", false)
                .on_press(move |s: &mut StudioApp| {
                    // Every input of the run, seed included, back into the open workflow.
                    if let Some(wf) = s.active_workflow_mut() {
                        wf.prompt = reuse_params.clone();
                    }
                    s.prompt_edit.replace_text(&prompt_text(&reuse_params));
                    let neg = negative_prompt_text(&reuse_params)
                        .map(|(_, _, n)| n)
                        .unwrap_or_default();
                    s.negative_edit.replace_text(&neg);
                    s.seed_mode = SeedMode::Fixed;
                }),
        )
        .child(
            action("viewer-fullscreen-button", &pixel_icons::EXPAND, "Full screen", false)
                .on_press_tx(|s: &mut StudioApp, tx: &mut Tx| open_fullscreen_viewer(s, tx)),
        )
}

fn build_results_rail(s: &StudioApp, t: &StudioTheme) -> El {
    let mut rail_col = col().w_full().gap(8.0).px(8.0).py(12.0);

    // SwarmUI's "Auto swap to images": while on, each finished image takes the stage.
    let follow = s.follow_latest;
    rail_col = rail_col.child(
        row()
            .key("rail-follow")
            .role("switch")
            .label(if follow { "Stop following new images" } else { "Follow new images" })
            .cursor(Cursor::Pointer)
            .w(60.0)
            .h(24.0)
            .gap(4.0)
            .center()
            .radius(4.0)
            .fill(if follow { t.p.coral_bg } else { t.p.card })
            .border(1.0, if follow { t.p.coral } else { t.p.frame })
            .on_press(|s: &mut StudioApp| {
                s.follow_latest = !s.follow_latest;
                if s.follow_latest
                    && let Some(id) = s.results.first().map(|r| r.id.clone())
                {
                    s.selected_result_id = Some(id);
                }
            })
            .child(text("FOLLOW").font(Type::PX).color(if follow { t.p.coral } else { t.p.muted })),
    );

    for job in &s.queue {
        let is_live = job.running;
        let tile = col()
            .size(60.0, 60.0)
            .radius(4.0)
            .fill(if is_live { t.p.coral_bg } else { t.p.card })
            .border(
                1.0,
                if is_live { t.p.coral } else { t.p.brass },
            )
            .center()
            .gap(3.0)
            .child(
                icon(
                    if is_live {
                        &pixel_icons::IMAGE
                    } else {
                        &pixel_icons::CLOCK
                    },
                    14.0,
                )
                .color(if is_live { t.p.coral } else { t.p.brass }),
            )
            .child(
                text(if is_live { "LIVE" } else { "QUEUED" })
                    .font(Type::PX)
                    .color(if is_live { t.p.coral } else { t.p.brass }),
            );
        rail_col = rail_col.child(tile);
    }

    const RAIL_LIMIT: usize = 24;
    for res in s.results.iter().take(RAIL_LIMIT) {
        let rid = res.id.clone();
        let is_sel = s.selected_result_id.as_deref() == Some(res.id.as_str());
        let mut tile = el()
            .key(format!("filmstrip-{}", res.prompt_id))
            .role("button")
            .label(res.title.clone())
            .cursor(Cursor::Pointer)
            .size(60.0, 60.0)
            .radius(4.0)
            .fill(t.p.deep)
            .on_press(move |s: &mut StudioApp| s.select_result(&rid));

        if let Some(img) = s.result_images.get(&res.id) {
            tile = tile.child(
                el().w_full()
                    .h_full()
                    .radius(2.0)
                    .clip_rounded(2.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
            );
        }

        if is_sel {
            tile = tile
                .border(2.0, t.p.coral)
                .box_shadow(t.hard_shadow());
        } else {
            tile = t.outlined(tile);
        }

        rail_col = rail_col.child(tile);
    }

    if s.results.len() > RAIL_LIMIT {
        let extra = s.results.len() - RAIL_LIMIT;
        let more_chip = t
            .outlined(
                row()
                    .role("button")
                    .label(format!("{extra} more results"))
                    .cursor(Cursor::Pointer)
                    .w(60.0)
                    .h(26.0)
                    .radius(4.0)
                    .fill(t.p.card)
                    .center()
                    .child(text(format!("{extra} MORE")).font(Type::PX).color(t.p.muted)),
            )
            .on_press(|s: &mut StudioApp| s.page = Page::Gallery);
        rail_col = rail_col.child(more_chip);
    }

    el().key("filmstrip")
        .w(76.0)
        .h_full()
        .min_h(0.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(rail_col)
}

fn shorten_model_name(raw: &str) -> String {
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

fn format_num(val: f64) -> String {
    if val.fract() == 0.0 {
        format!("{}", val as i64)
    } else {
        format!("{val:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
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
    let border = if active { t.p.coral } else { t.p.frame };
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

fn build_composer_deck(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let suggestions = s.current_tag_suggestions();
    let focused = s.prompt_edit.focused || s.negative_edit.focused;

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
        let mut tag_row = row().w_full().gap(6.0).center_y().scroll_x();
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
            if ev.is_command('\r') || (ev.key == Key::Enter && ev.mods.cmd) {
                s.generate(scene_clock().now);
                return true;
            }
            false
        })
        .key("positive-prompt-field");

    let pos_area = rune::auto_grow(pos_input, 2, 6).px(2.0).py(2.0);
    deck = deck.child(pos_area);

    // Negative prompt, always in view under the prompt as in SwarmUI.
    {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Optional: what to avoid (blurry, watermark, artifacts)", t.p.faint)
            .caret(t.p.coral, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_input_change(|s: &mut StudioApp, _| s.sync_prompt_edits_to_workflow())
            .on_input_key(|s: &mut StudioApp, ev, _| {
                if ev.is_command('\r') || (ev.key == Key::Enter && ev.mods.cmd) {
                    s.generate(scene_clock().now);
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

    // 3. Chip row + trailing Generate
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

    let mut chips = row().grow(1.0).min_w(0.0).gap(6.0).center_y().scroll_x();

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
            .and_then(|c| c.value.as_i64())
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

    // Negative prompt toggle chip ("−")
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
        .border(1.0, if s.show_negative { t.p.coral } else { t.p.frame })
        .on_press(|s: &mut StudioApp| s.show_negative = !s.show_negative)
        .child(
            text("NEGATIVE")
                .font(Type::PX_LABEL)
                .color(if s.show_negative { t.p.coral } else { t.p.muted }),
        );

    // TUNE chip (wrench icon)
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

    // Trailing controls: batch stepper, auto queue toggle, Generate / Stop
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
        .border(1.0, t.p.frame)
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
        .border(1.0, if s.auto_queue { t.p.coral } else { t.p.frame })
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
                .child(text("\u{2318}\u{21b5}").font(Type::PX).color(t.p.on_coral)),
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
        .border(1.0, if s.generate_menu_open { t.p.coral } else { t.p.frame })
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
                s.stop_runs();
                s.generate(scene_clock().now);
            },
        ));
    let generate_menu = Popover::new("generate-menu-popover")
        .trigger(menu_trigger)
        .placement(Placement::Top)
        .open(s.generate_menu_open)
        .on_close(|s: &mut StudioApp| s.generate_menu_open = false)
        .child(menu_body)
        .build(k, layer);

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

    // Generation settings live in the Controls panel on the right; the composer keeps only
    // what belongs to the prompt and the run.
    let _ = (chips, tune_chip, neg_toggle, auto_chip);
    let mut bottom_row = row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(status)
        .child(spacer())
        .child(batch_chip);
    if is_running {
        bottom_row = bottom_row.child(interrupt_btn);
    }
    let bottom_row = bottom_row.child(generate_btn).child(generate_menu);

    // Mount open chip popover into `layer`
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
            layer,
        );
    }

    deck.child(bottom_row)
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
    layer: &mut Vec<El>,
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
                                            .child(icon(&pixel_icons::TRASH, 12.0).color(t.p.muted)),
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
                                        let next = ((strength - 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(&nid_dec, "strength_model", json!(next));
                                    }))
                                    .child(
                                        text(format!("{strength:.2}"))
                                            .font(Type::PX)
                                            .color(t.p.ink),
                                    )
                                    .child(pixel_step_btn(t, "+", move |s| {
                                        let next = ((strength + 0.1) * 100.0).round() / 100.0;
                                        s.update_control_value(&nid_inc, "strength_model", json!(next));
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
            for (lbl, pw, ph, rw, rh) in presets {
                let active = cur_w == pw && cur_h == ph;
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
                            if let Some(wf) = s.active_workflow().cloned() {
                                for (nid, node) in &wf.prompt {
                                    if node.inputs.contains_key("width")
                                        && node.inputs.contains_key("height")
                                    {
                                        s.update_control_value(nid, "width", json!(pw));
                                        s.update_control_value(nid, "height", json!(ph));
                                    }
                                }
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
                        if let Ok(n) = s.chip_number_edit.text.trim().parse::<i64>() {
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
                    ControlKind::Number => build_number_popover(s, t, &ctrl.label.to_ascii_uppercase(), ctrl),
                    ControlKind::Boolean => {
                        let flag = ctrl.value.as_bool().unwrap_or(false);
                        let nid = ctrl.node_id.clone();
                        let kn = ctrl.key.clone();
                        col()
                            .w(220.0)
                            .gap(8.0)
                            .child(text(ctrl.label.to_ascii_uppercase()).font(Type::PX_LABEL).color(t.p.muted))
                            .child(row().gap(8.0).center_y().child(pixel_switch_el(t, flag, &ctrl.label, move |s| {
                                s.update_control_value(&nid, &kn, json!(!flag));
                            })).child(text(if flag { "ON" } else { "OFF" }).font(Type::PX).color(t.p.ink)))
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
                                        .border(1.0, if is_cur { t.p.coral } else { t.p.line })
                                        .on_press(move |s: &mut StudioApp| {
                                            s.update_control_value(&n, &kname, json!(chosen));
                                            s.open_chip = None;
                                        })
                                        .child(text(name.to_string()).font(Type::SMALL).color(t.p.ink)),
                                );
                            }
                        }
                        col()
                            .w(240.0)
                            .gap(8.0)
                            .child(text(ctrl.label.to_ascii_uppercase()).font(Type::PX_LABEL).color(t.p.muted))
                            .child(col().max_h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(list))
                    }
                    _ => col().w(200.0).child(text(ctrl.label.clone()).font(Type::SMALL).color(t.p.ink)),
                });
            }
        }
        _ => {}
    }

    if let Some(content) = body {
        layer.push(scrim("chip-popover-scrim", |s: &mut StudioApp| {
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
        layer.push(popover::anchored(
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
    let step = ctrl.step.unwrap_or(if val.fract() == 0.0 && ctrl.key != "cfg" && ctrl.key != "denoise" {
        1.0
    } else {
        0.5
    });
    let min = ctrl.min.unwrap_or(0.0);
    let max = ctrl.max.unwrap_or(if ctrl.key == "cfg" { 20.0 } else { 100.0 });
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
                .fill(if i < active_ticks { t.p.coral } else { t.p.line })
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
                let clamped = parsed.clamp(min, max);
                let jv = if step >= 1.0 && clamped.fract() == 0.0 {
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

fn pixel_step_btn(t: &StudioTheme, label: &str, on_click: impl Fn(&mut StudioApp) + 'static) -> El {
    row()
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .fill(t.p.panel)
        .border(1.0, t.p.frame)
        .on_press(on_click)
        .child(text(label.to_string()).font(Type::PX).color(t.p.ink))
}

fn pixel_switch_el(
    t: &StudioTheme,
    on: bool,
    label: &str,
    on_toggle: impl Fn(&mut StudioApp) + 'static,
) -> El {
    let track_fill = if on { t.p.coral } else { t.p.panel };
    let thumb_fill = if on { t.p.on_coral } else { t.p.ink };
    row()
        .role("switch")
        .label(label)
        .cursor(Cursor::Pointer)
        .w(28.0)
        .h(16.0)
        .padding(2.0)
        .radius(4.0)
        .fill(track_fill)
        .border(1.0, t.p.frame)
        .center_y()
        .on_press(on_toggle)
        .child(if on { spacer() } else { el() })
        .child(el().size(10.0, 10.0).radius(2.0).fill(thumb_fill))
        .child(if on { el() } else { spacer() })
}

fn compact_number_row(t: &StudioTheme, ctrl: &Control, label: &str) -> El {
    let val = ctrl.value.as_f64().unwrap_or(0.0);
    let step = ctrl.step.unwrap_or(64.0);
    let min = ctrl.min.unwrap_or(64.0);
    let max = ctrl.max.unwrap_or(4096.0);
    let nid_dec = ctrl.node_id.clone();
    let kn_dec = ctrl.key.clone();
    let nid_inc = ctrl.node_id.clone();
    let kn_inc = ctrl.key.clone();
    row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(text(label.to_string()).font(Type::PX_LABEL).color(t.p.muted))
        .child(spacer())
        .child(pixel_step_btn(t, "\u{2212}", move |s| {
            let next = (val - step).max(min);
            s.update_control_value(&nid_dec, &kn_dec, json!(next.round() as i64));
        }))
        .child(
            el().min_w(52.0)
                .center()
                .child(text(format_num(val)).font(Type::PX).color(t.p.ink)),
        )
        .child(pixel_step_btn(t, "+", move |s| {
            let next = (val + step).min(max);
            s.update_control_value(&nid_inc, &kn_inc, json!(next.round() as i64));
        }))
}

fn drawer_section_header(t: &StudioTheme, label: &str) -> El {
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .pt(6.0)
        .child(el().w(10.0).h(2.0).fill(t.p.coral))
        .child(text(label.to_string()).font(Type::PX_LABEL).color(t.p.muted))
}

/// The Controls panel docked on the Studio's trailing edge: the workflow's generation
/// settings in a few short groups, with every other input folded under ALL INPUTS.
pub fn build_controls_panel(s: &StudioApp, t: &StudioTheme, layer: &mut Vec<El>) -> El {
    let k = &t.kit;
    let Some(wf) = s.active_workflow() else {
        return col()
            .key("controls-panel")
            .w(CONTROLS_PANEL_WIDTH)
            .h_full()
            .padding(16.0)
            .fill(t.p.bg)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
            .child(text("No workflow open.").font(Type::SMALL).color(t.p.faint));
    };

    let controls = controls_for(&wf.prompt, &s.definitions);
    let model_controls: Vec<&Control> = controls
        .iter()
        .filter(|c| {
            matches!(
                c.key.as_str(),
                "ckpt_name" | "unet_name" | "vae_name" | "clip_name" | "model_name"
            )
        })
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

    let mut body = col().w_full().padding(14.0).gap(10.0);

    // Filter parameters (SwarmUI): typing narrows the panel to matching inputs from every node.
    let filter_input = rune::text_input(&s.controls_filter, Type::SMALL)
        .w_full()
        .color(t.p.ink)
        .placeholder("Filter parameters", t.p.faint)
        .caret(t.p.coral, k.selection())
        .on_edit(|s: &mut StudioApp| &mut s.controls_filter)
        .key("controls-filter");
    let mut filter_row = row()
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.p.panel)
        .border(
            if s.controls_filter.focused { 2.0 } else { 1.0 },
            if s.controls_filter.focused { t.p.coral } else { t.p.field_line },
        )
        .child(icon(&pixel_icons::SEARCH, 12.0).color(t.p.faint))
        .child(el().grow(1.0).min_w(0.0).child(filter_input));
    let query = s.controls_filter.text.trim().to_lowercase();
    if !query.is_empty() {
        filter_row = filter_row.child(
            el().role("button")
                .label("Clear filter")
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.controls_filter.replace_text(""))
                .child(icon(&pixel_icons::CLOSE, 11.0).color(t.p.muted)),
        );
    }
    body = body.child(filter_row);

    if !query.is_empty() {
        let matches: Vec<&Control> = controls
            .iter()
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
            body = body.child(render_tune_row(s, t, ctrl, wf.pinned.contains(&ctrl.id), true, layer));
        }
        return controls_panel_frame(s, t, wf, body);
    }

    // MODEL
    if !model_controls.is_empty() {
        body = body.child(drawer_section_header(t, "MODEL"));
        for ctrl in model_controls {
            body = body.child(render_tune_row(s, t, ctrl, wf.pinned.contains(&ctrl.id), false, layer));
        }
    }

    // LORAS
    body = body.child(drawer_section_header(t, "LORAS"));
    if lora_nodes.is_empty() {
        body = body.child(
            text("No LoRAs in this workflow.")
                .font(Type::SMALL)
                .color(t.p.faint),
        );
    }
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
                .radius(4.0)
                .fill(t.p.panel)
                .border(1.0, t.p.line)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(pixel_switch_el(t, enabled, &short, move |s| {
                            s.toggle_node_bypass(&nid_t);
                        }))
                        .child(text(short).font(Type::SMALL).color(t.p.ink))
                        .child(spacer())
                        .child(
                            el().role("button")
                                .label("Remove LoRA")
                                .cursor(Cursor::Pointer)
                                .on_press(move |s: &mut StudioApp| s.remove_lora_from_active(&nid_r))
                                .child(icon(&pixel_icons::TRASH, 12.0).color(t.p.muted)),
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
                .child(pixel_slider(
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
                    .fill(t.p.panel)
                    .center()
                    .gap(5.0)
                    .on_press(move |s: &mut StudioApp| s.add_lora_to_active(&first_lora))
                    .child(icon(&pixel_icons::PLUS, 12.0).color(t.p.ink))
                    .child(text("ADD LORA").font(Type::PX_LABEL).color(t.p.ink)),
            ),
        );
    }

    // SIZE
    if !size_controls.is_empty() {
        body = body.child(drawer_section_header(t, "SIZE"));
        for ctrl in size_controls {
            body = body.child(render_tune_row(s, t, ctrl, wf.pinned.contains(&ctrl.id), false, layer));
        }
    }

    // SAMPLING
    body = body.child(drawer_section_header(t, "SAMPLING"));
    let seed_idx = match s.seed_mode {
        SeedMode::Random => 0,
        SeedMode::Fixed => 1,
        SeedMode::Increment => 2,
    };
    body = body.child(
        col()
            .w_full()
            .gap(4.0)
            .child(text("Seed mode").font(Type::SMALL).color(t.p.ink))
            .child(
                SegmentedControl::new(&["Random", "Fixed", "+1"], Some(seed_idx))
                    .label("Seed behavior")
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
    for ctrl in sampling_controls {
        body = body.child(render_tune_row(s, t, ctrl, wf.pinned.contains(&ctrl.id), false, layer));
    }

    // OUTPUT
    body = body.child(drawer_section_header(t, "OUTPUT"));
    let out_idx = match s.output_mode {
        OutputMode::Workflow => 0,
        OutputMode::Save => 1,
        OutputMode::Preview => 2,
    };
    body = body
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
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text("Live preview").font(Type::SMALL).color(t.p.ink))
                .child(spacer())
                .child(pixel_switch_el(t, s.live_preview, "Live preview", |s| {
                    s.live_preview = !s.live_preview;
                })),
        );

    // PINNED: controls the user chose to keep in view, from ALL INPUTS.
    if !pinned_controls.is_empty() {
        body = body.child(drawer_section_header(t, "PINNED"));
        for ctrl in pinned_controls {
            body = body.child(render_tune_row(s, t, ctrl, true, false, layer));
        }
    }

    // Every other input stays behind one switch at the bottom, as SwarmUI's "Display
    // advanced options" does, with a count of what it hides.
    let all_open = s.section_all_open;
    body = body.child(
        row()
            .key("controls-all-inputs")
            .role("button")
            .label(if all_open { "Hide advanced inputs" } else { "Show advanced inputs" })
            .cursor(Cursor::Pointer)
            .w_full()
            .mt(6.0)
            .px(8.0)
            .h(30.0)
            .gap(8.0)
            .center_y()
            .radius(4.0)
            .border(1.0, t.p.line)
            .on_press(|s: &mut StudioApp| s.section_all_open = !s.section_all_open)
            .child(pixel_switch_el(t, all_open, "Show advanced inputs", |s| {
                s.section_all_open = !s.section_all_open
            }))
            .child(text("Show advanced").font(Type::SMALL).color(t.p.ink))
            .child(spacer())
            .child(
                text(format!("{} INPUTS", controls.len()))
                    .font(Type::PX)
                    .color(t.p.faint),
            ),
    );
    if all_open {
        body = body.child(drawer_section_header(t, "ADVANCED"));
        for ctrl in &controls {
            body = body.child(render_tune_row(s, t, ctrl, wf.pinned.contains(&ctrl.id), true, layer));
        }
    }

    controls_panel_frame(s, t, wf, body)
}

fn controls_panel_frame(_s: &StudioApp, t: &StudioTheme, wf: &comfy_core::types::Workflow, body: El) -> El {
    let header = row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .center_y()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("CONTROLS").font(Type::PX_LABEL).color(t.p.coral))
                .child(text(wf.name.clone()).font(Type::HEADING).color(t.p.ink)),
        )
        .child(
            el().key("controls-panel-hide")
                .role("button")
                .label("Hide controls")
                .cursor(Cursor::Pointer)
                .size(28.0, 28.0)
                .radius(4.0)
                .center()
                .on_press(|s: &mut StudioApp| s.inspector.toggle())
                .child(icon(&pixel_icons::PANEL, 14.0).color(t.p.muted)),
        );

    col()
        .key("controls-panel")
        .w(CONTROLS_PANEL_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(t.p.bg)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.p.line)
        .child(header)
        .child(
            el().key("inspector-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(body),
        )
}

pub const CONTROLS_PANEL_WIDTH: f32 = 320.0;

fn render_tune_row(
    s: &StudioApp,
    t: &StudioTheme,
    ctrl: &Control,
    is_pinned: bool,
    show_node: bool,
    layer: &mut Vec<El>,
) -> El {
    let k = &t.kit;
    let nid = ctrl.node_id.clone();
    let key_name = ctrl.key.clone();
    let select_key = format!("tune-sel-{}", ctrl.id);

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
                .width(152.0)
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
            pixel_switch_el(t, flag, &ctrl.label, move |s| {
                s.update_control_value(&nid, &key_name, json!(!flag));
            })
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
                let slider = pixel_slider(t, &ctrl.id, val, lo, hi, step, nid.clone(), key_name.clone());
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
                if matches!(ctrl.key.as_str(), "seed" | "noise_seed") { 132.0 } else { 88.0 },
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
                        .border(1.0, t.p.frame)
                        .hover(t.p.coral_bg)
                        .on_press(move |s: &mut StudioApp| {
                            let seed = rand_seed();
                            s.update_control_value(&nid_r, &kn_r, json!(seed));
                            s.seed_mode = SeedMode::Fixed;
                        })
                        .child(icon(&pixel_icons::RELOAD, 12.0).color(t.p.muted)),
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
            text(s_val).font(Type::PX).color(t.p.muted)
        }
    };
    let hovered = s.hovered_tune_ctrl.as_deref() == Some(ctrl.id.as_str());
    let cid_hover = ctrl.id.clone();
    let cid_pin = ctrl.id.clone();

    let pin_el = if is_pinned || hovered {
        el().role("button")
            .label(if is_pinned { "Unpin control" } else { "Pin control" })
            .cursor(Cursor::Pointer)
            .size(22.0, 22.0)
            .radius(4.0)
            .center()
            .on_press(move |s: &mut StudioApp| s.toggle_pin(&cid_pin))
            .child(
                icon(
                    if is_pinned {
                        &pixel_icons::PIN_ON
                    } else {
                        &pixel_icons::PIN
                    },
                    12.0,
                )
                .color(if is_pinned { t.p.coral } else { t.p.muted }),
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
        c = c.child(text(ctrl.node_title.clone()).font(Type::SMALL).color(t.p.faint));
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
fn number_field(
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
        .fill(t.p.panel);
    if editing {
        let input = rune::text_input(&s.number_edit, Type::PX)
            .w_full()
            .color(t.p.ink)
            .caret(t.p.coral, t.kit.selection())
            .on_edit(|s: &mut StudioApp| &mut s.number_edit)
            .on_input_key(|s: &mut StudioApp, ev, _| match ev.key {
                Key::Enter | Key::Tab => {
                    s.commit_number_edit();
                    true
                }
                Key::Escape => {
                    s.cancel_number_edit();
                    true
                }
                _ => false,
            })
            .key(format!("num-input-{id}"));
        return shell.border(2.0, t.p.coral).child(input);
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
        .border(1.0, t.p.field_line)
        .hover(t.p.card)
        .on_press(move |s: &mut StudioApp| s.begin_number_edit(target.clone(), &current))
        .child(spacer())
        .child(text(shown).font(Type::PX).color(t.p.ink))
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
fn pixel_slider(
    t: &StudioTheme,
    id: &str,
    val: f64,
    lo: f64,
    hi: f64,
    step: f64,
    nid: String,
    key: String,
) -> El {
    let frac = ((val - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let step = if step > 0.0 { step } else { 1.0 };
    row()
        .key(format!("slider-{id}"))
        .role("slider")
        .label(format!("{key} {}", format_num(val)))
        .cursor(Cursor::Pointer)
        .w_full()
        .h(16.0)
        .center_y()
        .on_drag(move |s: &mut StudioApp, d: &mut rune::Drag, _tx: &mut rune::Tx| {
            if d.cancelled() {
                return;
            }
            let f = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0));
            let v = ((lo + f * (hi - lo)) / step).round() * step;
            s.update_control_value(&nid, &key, number_json(v.clamp(lo, hi), step));
        })
        .child(el().grow(frac).min_w(0.0).h(4.0).fill(t.p.coral))
        .child(el().size(10.0, 12.0).fill(t.p.ink).border(1.0, t.p.frame))
        .child(el().grow(1.0 - frac).min_w(0.0).h(4.0).fill(t.p.field_line))
}

