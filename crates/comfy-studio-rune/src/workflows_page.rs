//! The Workflows page. The person's own workflows come first, as a gallery that fills the
//! width, each card with its cover, name, model, readiness and a Use button. The
//! built-in workflows follow in one grid with group filters, and the ones that need setup
//! fold into one line. One search covers both.
//!
//! Covers come from one pass over the takes (`workflow_chooser::latest_takes`), and the
//! model line reads each workflow's loader input, so no card scans the history.

use crate::preset_art::{self, Cover};
use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::theme::{StudioTheme, Type};
use crate::workflow_chooser::{self, Latest, cover_of, latest_takes};
use crate::{icons, ui};
use comfy_core::types::{ActionKind, Workflow, WorkflowSource};
use rune::{Color, Cursor, El, col, el, icon, memo, row, spacer, text};
use rune_kit::TextInput;

/// Built-in groups, in page order.
pub(crate) const GROUPS: [(&str, &rune::Icon); 4] = [
    ("Pictures", &icons::IMAGE),
    ("Edit", &icons::EDIT),
    ("Video", &icons::ANIMATE),
    ("Upscale", &icons::UPSCALE),
];

/// Side padding of the page.
const PAD: f32 = 24.0;
/// Space between cards.
const GAP: f32 = 12.0;
/// Narrowest card of the person's own workflows.
const OWN_MIN_W: f32 = 282.0;
/// Narrowest built-in card.
const BUILT_IN_MIN_W: f32 = 176.0;

/// The group a built-in workflow sits in, from what it does.
pub(crate) fn preset_group(actions: &[ActionKind]) -> usize {
    use ActionKind::*;
    if actions.contains(&Animate) {
        2
    } else if actions.contains(&Upscale) {
        3
    } else if actions.contains(&Create) || actions.contains(&Vary) && !actions.contains(&Edit) {
        0
    } else {
        1
    }
}

/// One line on what a built-in workflow is good for.
fn preset_blurb(id: &str, profile: &str) -> String {
    match id {
        "starter-sdxl" => "Any SDXL checkpoint, all-round pictures".into(),
        "starter-h3-create" => "Sharp 4 MP pictures that follow long prompts".into(),
        "starter-h3-gguf-create" => "H3 Image from a smaller GGUF file".into(),
        "starter-anima-dit" => "Anime and illustration".into(),
        "starter-flux3-create" => "Photoreal pictures and clean text".into(),
        "starter-zimage-create" => "Fast photoreal pictures".into(),
        "starter-krea2-create" => "Expressive pictures in 9 steps".into(),
        "starter-vary" => "New takes on a picture you made".into(),
        "starter-upscale" => "Four times bigger, quick".into(),
        "starter-upscale-refine" => "Bigger, then redrawn for fine detail".into(),
        "starter-seedvr2-upscale" => "Bigger photos with real texture".into(),
        id if id.contains("edit") => "Change a picture by describing it".into(),
        id if id.contains("animate") => "Turn a picture into a short clip".into(),
        _ => profile.into(),
    }
}

/// How many cards of at least `min` fit in `width`, and how wide each one is then.
pub(crate) fn grid_columns(width: f32, min: f32) -> (usize, f32) {
    let cols = (((width + GAP) / (min + GAP)).floor() as usize).max(1);
    let card = ((width - GAP * (cols - 1) as f32) / cols as f32).max(1.0);
    (cols, card)
}

/// Cards in rows of `cols`, left-aligned, the last row short.
fn grid(key: &str, cols: usize, cards: Vec<El>) -> El {
    let mut out = col().key(key.to_string()).w_full().gap(GAP + 6.0);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut line = row().w_full().gap(GAP).items_start();
        for card in cards.by_ref().take(cols) {
            line = line.child(card);
        }
        out = out.child(line);
    }
    out
}

/// Whether a workflow shows for the search, by its name, its picker name, its model file
/// or, for a built-in one, its blurb.
fn shows(s: &StudioApp, w: &Workflow, query: &str) -> bool {
    workflow_chooser::matches(s, w, query)
        || w.source == WorkflowSource::Starter
            && preset_blurb(&w.id, "").to_lowercase().contains(query)
}

/// Switch to a workflow through Create's one policy and open Create.
fn use_workflow(s: &mut StudioApp, id: &str) {
    s.pick_workflow_inner(id, Some(s.workflows_keep_subject));
    s.leave_graph_mode();
    s.workspace_mode = WorkspaceMode::App;
    s.page = Page::Studio;
    s.panel_details = false;
    s.inspect = false;
    s.inspect_panel = false;
}

/// A card's picture: the cover filling the frame, a pin in the top right corner and, for
/// the active workflow, a small "Active" mark in the top left.
fn picture(
    s: &StudioApp,
    t: &StudioTheme,
    w: &Workflow,
    cover: Option<Cover<'_>>,
    aspect: f32,
    holder: String,
    glyph: &'static rune::Icon,
) -> El {
    let art = match cover {
        Some(Cover::Comparison(pixels)) => el().pixels_fit(pixels, rune::SurfaceFit::Fit),
        Some(Cover::Take(r)) => {
            let rid = r.id.clone();
            let key = format!("{holder}-{}", r.id);
            crate::compare::media(s, r, t, rune::SurfaceFit::Fit)
                .key(key)
                .on_visible(move |s: &mut StudioApp, on, _| {
                    s.set_image_visible(&rid, &holder, on);
                    if on {
                        if s.asset_retry.get(&rid).is_some_and(|r| r.0 >= 5) {
                            s.asset_retry.remove(&rid);
                        }
                        s.ensure_result_asset_loaded(&rid);
                    }
                })
        }
        Some(Cover::Drawn(name)) => match s.preset_art_image(name) {
            Some(img) => el().fill(t.p.well).pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            None => el().fill(t.p.well).center().child(icon(glyph, 22.0).color(t.p.faint)),
        },
        None => col().center().gap(8.0).fill(t.p.accent_bg)
            .child(icon(glyph, 28.0).color(t.p.accent_text))
            .child(text("No preview yet").font(Type::SMALL).color(t.p.muted)),
    };
    let pinned = s.quick_pins.iter().any(|p| p == &w.id);
    let name = s.preset_name(w);
    let id_pin = w.id.clone();
    let pin = row()
        .key(format!("wf-pin-{}", w.id))
        .role("button")
        .label(if pinned { format!("Unpin {name}") } else { format!("Pin {name}") })
        .help(format!("{} in Create (P)", if pinned { "Unpin" } else { "Pin" }))
        .checked(pinned)
        .focusable(false)
        .pin(None, Some(8.0), Some(8.0), None)
        .size(26.0, 26.0)
        .radius(8.0)
        .center()
        .cursor(Cursor::Pointer)
        .fill(if pinned { t.p.accent } else { t.p.glass })
        .hover(if pinned { t.p.accent_hover } else { t.p.glass_hover })
        .on_press(move |s: &mut StudioApp| s.toggle_quick_pin(&id_pin))
        .child(icon(if pinned { &icons::PIN_ON } else { &icons::PIN }, 13.0).color(if pinned {
            t.p.on_accent
        } else {
            t.p.glass_muted
        }));
    let mut frame = el()
        .w_full()
        .aspect_ratio(aspect)
        .radius(StudioTheme::R_MD)
        .clip_rounded(StudioTheme::R_MD)
        .fill(t.p.well)
        .child(art.absolute(0.0, 0.0).w_full().h_full())
        .child(pin);
    if w.id == s.active_workflow_id {
        frame = frame.child(
            row()
                .key(format!("wf-active-{}", w.id))
                .pin(Some(8.0), None, None, Some(8.0))
                .h(22.0)
                .px(8.0)
                .radius(11.0)
                .fill(t.p.accent)
                .gap(4.0)
                .center_y()
                .child(icon(&icons::CHECK, 13.0).color(t.p.on_accent))
                .child(text("In Create").font(Type::SECTION).color(t.p.on_accent)),
        );
    }
    // The partial graph can still have a model and a Create action even when
    // conversion issues prevent Run as saved. Keep the model line visible.
    if w.source == WorkflowSource::Starter && let Some(issue) = w.issues.first() {
        frame = frame.child(
            row()
                .key(format!("wf-export-{}", w.id))
                .pin(None, None, Some(8.0), Some(8.0))
                .h(22.0)
                .px(8.0)
                .radius(11.0)
                .fill(t.p.glass)
                .center_y()
                .help(format!("Run as saved needs an API export. {issue}"))
                .child(text("Needs API export").font(Type::SMALL).color(t.p.glass_ink)),
        );
    }
    frame
}

/// The pressable top of a card, picture and words: pressing it or Return uses the
/// workflow, P pins it, Alt+Up and Alt+Down move a pin, a right-click picks its cover.
fn card_face(s: &StudioApp, t: &StudioTheme, w: &Workflow, key: String) -> El {
    let (id_use, id_key, id_menu) = (w.id.clone(), w.id.clone(), w.id.clone());
    col()
        .key(key)
        .role("button")
        .label(format!("Use {}", s.preset_name(w)))
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .w_full()
        .gap(2.0)
        .radius(StudioTheme::R_MD)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut StudioApp| use_workflow(s, &id_use))
        .on_key(move |s: &mut StudioApp, ev, _| workflow_chooser::row_keys(s, &id_key, ev))
        .on_secondary_press(move |s: &mut StudioApp, at: rune::PointerPress, tx: &mut rune::Tx| {
            open_cover_menu(s, &id_menu, at, tx)
        })
}

/// The detail under a card's name: model, file, recipe or imported, unsaved edits. Most
/// workflows come from the server, so that goes unsaid.
fn own_detail(s: &StudioApp, w: &Workflow) -> String {
    let mut line = workflow_chooser::detail_line(s, w);
    let mut add = |part: &str| {
        if !line.is_empty() {
            line.push_str(" \u{00b7} ");
        }
        line.push_str(part);
    };
    if w.source == WorkflowSource::Imported {
        add(w.source.label());
    }
    if s.unsaved(w) {
        add("unsaved");
    }
    line
}

/// One of the person's own workflows: picture, name, model or what it needs, then Use and
/// its tools.
fn own_card(s: &StudioApp, t: &StudioTheme, w: &Workflow, width: f32, latest: &Latest<'_>) -> El {
    let active = w.id == s.active_workflow_id;
    let blocker = s.workflow_blocker(w);
    let caps = s.capabilities(w);
    let supported = s.allowed_actions(w);
    let uses_open = s.workflow_uses_open.as_deref() == Some(w.id.as_str());
    let name = s.preset_name(w);

    let cover = cover_of(s, w, latest);
    let aspect = match &cover {
        Some(Cover::Comparison(pixels)) => {
            let (width, height) = pixels.size();
            width as f32 / height as f32
        }
        Some(Cover::Take(take)) => crate::stage::tile_aspect(take),
        _ => 1.5,
    };
    let art = picture(
        s, t, w, cover, aspect.clamp(0.9, 1.6),
        format!("wf-cover-{}", w.id), GROUPS[preset_group(&caps.actions)].1,
    );
    let detail = own_detail(s, w);
    let mut lines = col().w_full().px(4.0).pt(8.0).gap(3.0).min_h(78.0)
        .child(
            text(name.clone()).font(Type::HEADING).color(t.p.ink).max_lines(2)
                .help(name).key(format!("wf-name-{}", w.id)),
        )
        .child(text(detail.clone()).font(Type::SMALL).color(t.p.muted).truncate().help(detail));
    let loras: Vec<_> = s.workflow_loras(w).into_iter()
        .filter(|(_, _, _, on)| *on)
        .map(|(_, file, weight, _)| format!("{} × {weight:.2}", crate::composer::lora_label(&file)))
        .collect();
    if let Some(first) = loras.first() {
        let more = if loras.len() > 1 { format!(" +{}", loras.len() - 1) } else { String::new() };
        lines = lines.child(
            text(format!("LoRA · {first}{more}")).key(format!("wf-lora-{}", w.id))
                .font(Type::SMALL).color(t.p.accent_text).truncate().help(loras.join("\n")),
        );
    }
    if let Some(issue) = w.issues.first() {
        lines = lines.child(
            text("Needs API export").key(format!("wf-export-{}", w.id))
                .font(Type::SMALL).color(t.p.warn).help(format!("Run as saved needs an API export. {issue}")),
        );
    } else if let Some(why) = &blocker {
        lines = lines.child(text(why.clone()).font(Type::SMALL).color(t.p.warn).truncate().help(why.clone()));
    }

    let uses = if supported.is_empty() {
        "Not used".to_string()
    } else {
        let first = supported[0].label().to_string();
        if supported.len() > 1 {
            format!("{first} +{}", supported.len() - 1)
        } else {
            first
        }
    };
    let uses_help = if supported.is_empty() {
        "Not used in Create".to_string()
    } else {
        format!(
            "Used for {}",
            supported.iter().map(|a| a.label().to_lowercase()).collect::<Vec<_>>().join(", ")
        )
    };
    let (id_app, id_graph, id_dup, id_ren, id_uses) =
        (w.id.clone(), w.id.clone(), w.id.clone(), w.id.clone(), w.id.clone());
    let name_ren = w.name.clone();
    let open = ui::button(
        if width < 310.0 { "Open" } else { "Open in Create" },
        if active { ui::ButtonVariant::Primary } else { ui::ButtonVariant::Secondary },
        ui::ButtonSize::Sm, false, t,
        move |s: &mut StudioApp| use_workflow(s, &id_app),
    )
    .help("Open this workflow with its model, LoRAs and sampling settings.")
    .key(format!("wf-use-{}", w.id));
    let tools = row().w_full().center_y().pt(6.0)
        .child(open)
        .child(
            ghost_text_button(t, &uses, &uses_help, uses_open, move |s: &mut StudioApp| {
                s.workflow_uses_open =
                    (s.workflow_uses_open.as_deref() != Some(id_uses.as_str())).then(|| id_uses.clone())
            })
            .key(format!("wf-uses-{}", w.id)),
        )
        .child(spacer())
        .child(
            ui::icon_button(&icons::GRAPH, "Edit in graph", false, false, t, move |s: &mut StudioApp| {
                s.sync_prompt_edits_to_workflow();
                s.select_workflow(&id_graph);
                s.enter_graph_mode();
                s.page = Page::Studio;
            })
            .key(format!("wf-graph-{}", w.id)),
        )
        .child(
            ui::icon_button(&icons::COPY, "Duplicate workflow", false, false, t, move |s: &mut StudioApp| {
                s.duplicate_tab(&id_dup)
            })
            .key(format!("wf-dup-{}", w.id)),
        )
        .child(
            ui::icon_button(&icons::PENCIL, "Rename workflow", false, false, t, move |s: &mut StudioApp| {
                s.rename_tab_id = Some(id_ren.clone());
                s.rename_tab_input.replace_text(&name_ren);
            })
            .key(format!("wf-ren-{}", w.id)),
        );

    let face = card_face(s, t, w, format!("wf-row-{}", w.id))
        .child(art)
        .child(lines);
    let mut card = col()
        .key(format!("wf-card-{}", w.id))
        .w(width)
        .padding(8.0)
        .radius(StudioTheme::R_LG)
        .fill(if active { t.p.raised.mix(t.p.accent, 0.04) } else { t.p.raised })
        .border(1.5, if active { t.p.accent } else { t.p.line })
        .hover(t.p.raised.mix(t.p.accent, 0.08))
        .child(face)
        .child(tools);
    if uses_open {
        let key = comfy_core::capabilities::workflow_key(w);
        let mut use_for = row()
            .key(format!("wf-use-for-{}", w.id))
            .w_full()
            .px(2.0)
            .pt(6.0)
            .gap(4.0)
            .flex_wrap();
        for a in ActionKind::ALL {
            let key = key.clone();
            let current = supported.clone();
            let selected = current.contains(&a);
            use_for = use_for.child(ui::button(
                a.label(),
                if selected { ui::ButtonVariant::Secondary } else { ui::ButtonVariant::Ghost },
                ui::ButtonSize::Sm,
                caps.blocked.is_some() || a.needs_source() != caps.source_slot.is_some(),
                t,
                move |s: &mut StudioApp| {
                    let mut actions = current.clone();
                    if selected {
                        actions.retain(|b| *b != a)
                    } else {
                        actions.push(a)
                    }
                    s.workflow_actions.insert(key.clone(), actions);
                    s.graph_revision += 1;
                    s.preferences_dirty = true;
                    s.save_settings()
                },
            ))
        }
        card = card.child(use_for);
    }
    card
}

/// One built-in workflow: what it makes, then its name and one line. The card uses it.
fn built_in_card(s: &StudioApp, t: &StudioTheme, w: &Workflow, width: f32, latest: &Latest<'_>) -> El {
    let caps = s.capabilities(w);
    let group = preset_group(&caps.actions);
    let profile = comfy_core::models::profile(caps.family).name;
    let lines = col()
        .w_full()
        .px(4.0)
        .pt(6.0)
        .gap(1.0)
        .child(text(s.preset_name(w)).font(Type::LABEL).color(t.p.ink).truncate())
        .child(text(preset_blurb(&w.id, profile)).font(Type::SMALL).color(t.p.muted).truncate());
    let face = card_face(s, t, w, format!("preset-tile-{}", w.id))
        .child(picture(
            s,
            t,
            w,
            cover_of(s, w, latest),
            16.0 / 10.0,
            format!("preset-cover-{}", w.id),
            GROUPS[group].1,
        ))
        .child(lines);
    let active = w.id == s.active_workflow_id;
    col()
        .key(format!("preset-card-{}", w.id))
        .w(width)
        .padding(6.0)
        .pb(8.0)
        .radius(StudioTheme::R_LG)
        .fill(if active { t.p.accent_bg } else { Color::TRANSPARENT })
        .hover(if active { t.p.accent_bg } else { t.p.hover })
        .child(face)
}

/// Right-clicking a card can also restore its default comparison picture.
fn open_cover_menu(s: &mut StudioApp, id: &str, at: rune::PointerPress, tx: &mut rune::Tx) {
    if !rune::popup_menu_supported() {
        return;
    }
    let Some(w) = s.workflows.iter().find(|w| w.id == id) else {
        return;
    };
    let latest = latest_takes(s);
    let current = s.workflow_covers.get(id).map(String::as_str);
    let favorite = latest.favorites.get(w.name.as_str());
    let checked = match cover_of(s, w, &latest) {
        _ if current == Some(preset_art::LATEST) => Some("latest"),
        Some(Cover::Comparison(_)) => Some("comparison"),
        Some(Cover::Drawn(_)) => Some("drawn"),
        Some(Cover::Take(r)) if favorite.is_some_and(|f| f.id == r.id) => Some("favorite"),
        Some(Cover::Take(r)) if current != Some(&r.id) => Some("latest"),
        _ => None,
    };
    let mut menu = rune::PopupMenu::new();
    if s.comparison_covers.get(s.project_server(), w).is_some() {
        menu = menu.item(
            rune::PopupItem::new("comparison", "Show comparison picture")
                .checked(checked == Some("comparison")),
        );
    }
    let menu = menu
        .item(
            rune::PopupItem::new("favorite", "Use most recent favorite")
                .enabled(favorite.is_some())
                .checked(checked == Some("favorite")),
        )
        .item(
            rune::PopupItem::new("latest", "Show latest picture")
                .enabled(latest.takes.contains_key(w.name.as_str()))
                .checked(checked == Some("latest")),
        )
        .item(
            rune::PopupItem::new("drawn", "Show built-in picture")
                .checked(checked == Some("drawn")),
        );
    let id = id.to_string();
    tx.popup_menu(menu, at, move |s: &mut StudioApp, picked, _| {
        choose_cover(s, id, picked);
    });
}

fn choose_cover(s: &mut StudioApp, id: String, picked: Option<&str>) {
    match picked {
        Some("favorite") => {
            let Some(w) = s.workflows.iter().find(|w| w.id == id) else { return };
            let Some(take) = latest_takes(s).favorites.get(w.name.as_str()).copied() else { return };
            s.workflow_covers.insert(id, take.id.clone());
        }
        Some("comparison") => {
            s.workflow_covers.remove(&id);
        }
        Some("latest") => {
            s.workflow_covers.insert(id, preset_art::LATEST.to_string());
        }
        Some("drawn") => {
            s.workflow_covers.insert(id, preset_art::BUNDLED.to_string());
        }
        _ => return,
    }
    s.save_settings();
}

/// The person's own workflows in page order: pinned ones first in pin order, then the
/// rest as they are listed.
pub(crate) fn own_workflows<'a>(s: &'a StudioApp, query: &str) -> Vec<&'a Workflow> {
    let mine = |w: &&Workflow| w.source != WorkflowSource::Starter && shows(s, w, query);
    let mut out: Vec<&Workflow> = s
        .quick_pins
        .iter()
        .filter_map(|id| s.workflows.iter().find(|w| &w.id == id))
        .filter(mine)
        .collect();
    out.extend(s.workflows.iter().filter(mine).filter(|w| !s.quick_pins.contains(&w.id)));
    out
}

/// The built-in workflows that run here, each with its group, in group then preference
/// order, and the ones that need setup with why.
#[allow(clippy::type_complexity)]
pub(crate) fn built_ins<'a>(
    s: &'a StudioApp,
    query: &str,
) -> (Vec<(&'a Workflow, usize)>, Vec<(&'a Workflow, usize, String)>) {
    let mut ready = Vec::new();
    let mut waiting = Vec::new();
    for w in s.workflows.iter().filter(|w| w.source == WorkflowSource::Starter) {
        if !shows(s, w, query) {
            continue;
        }
        let group = preset_group(&s.capabilities(w).actions);
        match s.workflow_blocker(w) {
            Some(why) => waiting.push((w, group, why)),
            None => ready.push((w, group)),
        }
    }
    let order = |w: &Workflow, g: usize| (g, comfy_core::workflows::starter_preference(&w.id));
    ready.sort_by_key(|(w, g)| order(w, *g));
    waiting.sort_by_key(|(w, g, _)| order(w, *g));
    (ready, waiting)
}

/// The built-in section: a label with group filters, one grid, then the fold of the ones
/// that need setup.
fn built_in_section(s: &StudioApp, t: &StudioTheme, query: &str, width: f32, latest: &Latest<'_>, lead: bool) -> El {
    let (ready, waiting) = built_ins(s, query);
    if ready.is_empty() && waiting.is_empty() {
        return el();
    }
    let mut counts = [0usize; 4];
    for (_, g) in &ready {
        counts[*g] += 1;
    }
    // A search shows every group, so nothing it finds hides behind a filter.
    let group = s.workflows_group.filter(|g| query.is_empty() && counts.get(*g).is_some_and(|n| *n > 0));
    let tab = |label: String, key: String, on: bool, pick: Option<usize>| {
        ui::button(
            &label,
            if on { ui::ButtonVariant::Secondary } else { ui::ButtonVariant::Ghost },
            ui::ButtonSize::Sm,
            false,
            t,
            move |s: &mut StudioApp| s.workflows_group = pick,
        )
        .key(key)
    };
    let mut head = row()
        .w_full()
        .center_y()
        .gap(4.0)
        .child(
            text(if lead { "Start with a built-in workflow" } else { "Built in" })
                .font(if lead { Type::HEADING } else { Type::SECTION })
                .color(if lead { t.p.ink } else { t.p.faint }),
        )
        .child(spacer());
    if query.is_empty() && counts.iter().filter(|n| **n > 0).count() > 1 {
        head = head.child(tab("All".into(), "wf-group-all".into(), group.is_none(), None));
        for (i, (label, _)) in GROUPS.iter().enumerate() {
            if counts[i] > 0 {
                head = head.child(tab(
                    format!("{label} {}", counts[i]),
                    format!("wf-group-{}", label.to_lowercase()),
                    group == Some(i),
                    Some(i),
                ));
            }
        }
    }
    let (cols, card_w) = grid_columns(width, BUILT_IN_MIN_W);
    let cards: Vec<El> = ready
        .iter()
        .filter(|(_, g)| group.is_none_or(|want| want == *g))
        .map(|(w, _)| built_in_card(s, t, w, card_w, latest))
        .collect();
    let mut out = col().key("wf-built-in").w_full().gap(12.0).child(head);
    if !cards.is_empty() {
        out = out.child(grid("wf-built-in-grid", cols, cards));
    }
    // The ones that need a model or a node first, folded into one quiet line and opened to
    // one line each with what's missing.
    let waiting: Vec<_> = waiting.into_iter().filter(|(_, g, _)| group.is_none_or(|want| want == *g)).collect();
    if !waiting.is_empty() {
        let open = s.workflows_setup_open || !query.is_empty();
        let count = waiting.len();
        let mut block = col().w_full().gap(4.0).child(
            row()
                .key("presets-needs-setup")
                .role("button")
                .label("Needs setup")
                .h(28.0)
                .gap(6.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut StudioApp| s.workflows_setup_open = !s.workflows_setup_open)
                .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 12.0).color(t.p.faint))
                .child(
                    text(if count == 1 {
                        "1 more needs setup".to_string()
                    } else {
                        format!("{count} more need setup")
                    })
                    .font(Type::SMALL)
                    .color(t.p.muted),
                ),
        );
        if open {
            for (w, g, why) in waiting {
                block = block.child(
                    row()
                        .key(format!("preset-blocked-{}", w.id))
                        .w_full()
                        .h(26.0)
                        .pl(18.0)
                        .gap(10.0)
                        .center_y()
                        .child(text(s.preset_name(w)).font(Type::SMALL).color(t.p.muted).w(190.0).truncate())
                        .child(text(GROUPS[g].0).font(Type::SMALL).color(t.p.faint).w(70.0))
                        .child(text(why).font(Type::SMALL).color(t.p.faint).grow(1.0).min_w(0.0).truncate()),
                );
            }
        }
        out = out.child(block);
    }
    out
}

pub fn build_workflows_page(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.workflow_search.text.trim().to_lowercase();
    let page_w = memo::layout_with("workflows-page", |[_, _, w, _]| w).unwrap_or(1440.0);
    let width = (page_w - PAD * 2.0 - 4.0).max(BUILT_IN_MIN_W);
    let latest = latest_takes(s);
    let mine = own_workflows(s, &query);
    let total_mine = s.workflows.iter().filter(|w| w.source != WorkflowSource::Starter).count();

    let mut header = row()
        .w_full()
        .px(PAD)
        .pt(20.0)
        .pb(10.0)
        .gap(12.0)
        .center_y()
        .child(text("Workflows").font(Type::TITLE).color(t.p.ink))
        .child(
            row().gap(8.0).center_y().pl(8.0)
                .child(ui::switch(s.workflows_keep_subject, false, t, |s: &mut StudioApp| {
                    s.workflows_keep_subject = !s.workflows_keep_subject;
                }).key("wf-keep-subject").label("Keep subject"))
                .child(text("Keep subject").font(Type::LABEL).color(t.p.muted))
                .help("Put your current subject after the new workflow's style tags. Turn off to use its own prompt. Avoid always stays with the workflow."),
        )
        .child(spacer())
        .child(
            TextInput::new(&s.workflow_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Workflow, model or LoRA")
                .width(Some(if page_w < 1000.0 { 200.0 } else { 260.0 }))
                .on_edit(|s: &mut StudioApp| &mut s.workflow_search)
                .on_submit(|s: &mut StudioApp, _| {
                    let query = s.workflow_search.text.trim().to_lowercase();
                    let first = own_workflows(s, &query)
                        .first()
                        .map(|w| w.id.clone())
                        .or_else(|| built_ins(s, &query).0.first().map(|(w, _)| w.id.clone()));
                    if let Some(id) = first {
                        use_workflow(s, &id);
                    }
                })
                .build(k)
                .key("workflows-search"),
        );
    if !s.demo_mode && s.connection == comfy_core::types::ConnectionState::Connected {
        header = header.child(
            ui::button(
                if s.workflow_sync_active { "Syncing..." } else { "Sync" },
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                s.workflow_sync_active,
                t,
                StudioApp::refresh_server_workflows,
            )
            .help("Refresh workflows and recipes from ComfyUI".to_string())
            .key("wf-page-sync"),
        );
    }
    let header = header.child(
        ui::button("New workflow", ui::ButtonVariant::Primary, ui::ButtonSize::Md, false, t, |s: &mut StudioApp| {
            s.new_workflow_tab()
        })
        .key("wf-page-new"),
    );

    let built_in_any = {
        let (ready, waiting) = built_ins(s, &query);
        !ready.is_empty() || !waiting.is_empty()
    };
    if !query.is_empty() && mine.is_empty() && !built_in_any {
        let nothing = col()
            .key("workflows-nothing")
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .gap(10.0)
            .child(crate::dither::empty_mark(t, &icons::SEARCH))
            .child(text("Nothing matches").font(Type::HEADING).color(t.p.ink).pt(4.0))
            .child(el().h(4.0))
            .child(
                ui::button("Clear search", ui::ButtonVariant::Secondary, ui::ButtonSize::Md, false, t, |s: &mut StudioApp| {
                    s.workflow_search.replace_text("")
                })
                .key("workflows-clear-search"),
            );
        return page(t, header, nothing);
    }

    let mut own_head = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text("Your workflows").font(Type::HEADING).color(t.p.ink))
        .child(
            text(if query.is_empty() {
                format!("{total_mine}")
            } else {
                format!("{} of {total_mine}", mine.len())
            })
            .font(Type::NUM_SM)
            .color(t.p.faint),
        );
    if !s.demo_mode && s.connection == comfy_core::types::ConnectionState::Connected {
        own_head = own_head.child(spacer()).child(
            row().center_y().gap(8.0)
                .child(ui::switch(s.show_all_workflows, s.workflow_sync_active, t, |s: &mut StudioApp| {
                    s.show_all_workflows = !s.show_all_workflows;
                    s.refresh_server_workflows();
                }).key("wf-show-all").label("Show all server workflows"))
                .child(text("Show all").font(Type::LABEL).color(t.p.muted))
                .help("Include archived workflows and those needing setup. Pin a workflow to keep it in the default list."),
        );
    }
    let own = if mine.is_empty() {
        col().w_full().gap(8.0).child(own_head).child(
            text(if query.is_empty() {
                "Workflows you import, save or load from the server show up here."
            } else {
                "None of yours match that search."
            })
            .font(Type::SMALL)
            .color(t.p.muted)
            .key(if query.is_empty() { "workflows-empty" } else { "workflows-no-match" }),
        )
    } else {
        let (cols, card_w) = grid_columns(width, OWN_MIN_W);
        let cards = mine.iter().map(|w| own_card(s, t, w, card_w, &latest)).collect();
        col().w_full().gap(12.0).child(own_head).child(grid("wf-own-grid", cols, cards))
    };

    // With nothing of their own yet, the built-in ones lead so a first visit can start.
    let lead = total_mine == 0 && query.is_empty();
    let built_in = built_in_section(s, t, &query, width, &latest, lead);
    let mut body = col().w_full().px(PAD).pt(8.0).pb(32.0).gap(36.0);
    body = if lead { body.child(built_in).child(own) } else { body.child(own).child(built_in) };
    page(t, header, ui::scroll_viewport("workflows-scroll", body))
}

fn page(t: &StudioTheme, header: El, body: El) -> El {
    col()
        .key("workflows-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.p.canvas)
        .child(header)
        .child(body)
}

/// A quiet text button that shows a choice's current state, like "Create +1".
fn ghost_text_button(t: &StudioTheme, label: &str, help: &str, active: bool, f: impl Fn(&mut StudioApp) + 'static) -> El {
    row()
        .role("button")
        .label(help.to_string())
        .help(help.to_string())
        .h(28.0)
        .px(8.0)
        .center_y()
        .gap(4.0)
        .radius(14.0)
        .cursor(Cursor::Pointer)
        .fill(if active { t.p.hover } else { Color::TRANSPARENT })
        .hover(t.p.hover)
        .on_press(f)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted))
        .child(icon(if active { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 11.0).color(t.p.faint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn comparison_fixture() -> (StudioApp, Workflow) {
        let mut s = StudioApp::init();
        s.demo_mode = false;
        s.profile.url = "http://example.test".into();
        s.comparison_covers = preset_art::ComparisonCovers::decode(
            s.project_server(),
            &preset_art::test_manifest(),
            Default::default(),
        );
        let mut w = comfy_core::workflows::starter_workflow();
        w.source = WorkflowSource::Server;
        w.name = "Same display name".into();
        w.id = "synthetic-workflow".into();
        w.server = Some(s.profile.url.clone());
        w.server_file = Some("workflows/nested/Picture.json".into());
        s.workflows.push(w.clone());
        s.results.clear();
        (s, w)
    }

    fn add_take(s: &mut StudioApp, w: &Workflow, id: &str, created: u64) {
        let mut take = comfy_core::demo::demo_results()
            .into_iter()
            .find(|r| r.media == comfy_core::types::MediaKind::Image && !r.animated)
            .unwrap();
        take.workflow = w.name.clone();
        take.server = s.profile.url.clone();
        take.id = id.into();
        take.created = created;
        s.results.push(Arc::new(take));
        s.invalidate_takes();
    }

    fn selected<'a>(s: &'a StudioApp, w: &Workflow) -> Option<Cover<'a>> {
        cover_of(s, w, &latest_takes(s))
    }

    #[test]
    fn favorite_is_the_fallback_cover_without_overriding_explicit_choices() {
        let (mut s, w) = comparison_fixture();
        s.comparison_covers = Default::default();
        add_take(&mut s, &w, "best", 1);
        add_take(&mut s, &w, "new", 2);
        s.favorites.insert("best".into());
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "best"));
        choose_cover(&mut s, w.id.clone(), Some("latest"));
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "new"));
        choose_cover(&mut s, w.id.clone(), Some("favorite"));
        assert_eq!(s.workflow_covers[&w.id], "best");
        s.missing_files.insert("best".into());
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "new"));
    }

    #[test]
    fn comparison_cover_survives_new_takes_and_history_eviction() {
        let (mut s, w) = comparison_fixture();
        let pixels = s.comparison_covers.images.values().next().unwrap().signature();
        for (id, created) in [("first", 1), ("second", 2)] {
            add_take(&mut s, &w, id, created);
            assert!(matches!(selected(&s, &w), Some(Cover::Comparison(p)) if p.signature() == pixels));
        }
        s.results.clear();
        assert!(matches!(selected(&s, &w), Some(Cover::Comparison(p)) if p.signature() == pixels));
        s.enter_demo();
        assert!(s.comparison_covers.images.is_empty());
    }

    #[test]
    fn comparison_cover_respects_saved_choices_and_can_be_restored() {
        let (mut s, w) = comparison_fixture();
        add_take(&mut s, &w, "first", 1);
        add_take(&mut s, &w, "second", 2);
        crate::stage::run_tile_menu(&mut s, "first", "Use as workflow cover");
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "first"));
        s.results.remove(0);
        s.invalidate_takes();
        assert!(matches!(selected(&s, &w), Some(Cover::Comparison(_))));
        choose_cover(&mut s, w.id.clone(), Some("latest"));
        assert_eq!(s.settings_snapshot().workflow_covers[&w.id], preset_art::LATEST);
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "second"));
        add_take(&mut s, &w, "third", 3);
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "third"));
        choose_cover(&mut s, w.id.clone(), Some("drawn"));
        assert!(matches!(selected(&s, &w), Some(Cover::Drawn(_))));
        choose_cover(&mut s, w.id.clone(), Some("comparison"));
        assert!(!s.settings_snapshot().workflow_covers.contains_key(&w.id));
        assert!(matches!(selected(&s, &w), Some(Cover::Comparison(_))));
    }

    #[test]
    fn comparison_cover_requires_exact_server_and_path_before_falling_back() {
        let (mut s, mut w) = comparison_fixture();
        w.server = Some("http://other.test".into());
        assert!(selected(&s, &w).is_none());
        w.server = Some(s.profile.url.clone());
        for path in ["workflows/Picture.json", "workflows/nested/picture.json"] {
            w.server_file = Some(path.into());
            assert!(selected(&s, &w).is_none());
        }
        add_take(&mut s, &w, "still", 1);
        add_take(&mut s, &w, "demo|ignored", 2);
        add_take(&mut s, &w, "animated", 3);
        Arc::make_mut(&mut s.results[2]).animated = true;
        assert!(matches!(selected(&s, &w), Some(Cover::Take(r)) if r.id == "still"));
        let starter = comfy_core::workflows::starter_workflow();
        assert!(matches!(selected(&s, &starter), Some(Cover::Drawn(_))));
    }
}
