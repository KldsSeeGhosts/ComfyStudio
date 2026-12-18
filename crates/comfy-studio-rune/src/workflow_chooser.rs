//! The one workflow chooser on Create: a search field, pinned favorites first, then every
//! workflow that can run in this mode, each with its picture, readable name and a short
//! line naming its model. Every pick goes through `StudioApp::pick_workflow`.
//!
//! It is built only while open. Covers come from one pass over the takes, and the model
//! line reads each workflow's loader input directly instead of building its controls.

use crate::controls::shorten_model_name;
use crate::preset_art::{self, Cover};
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use crate::{icons, ui};
use comfy_core::types::{GenerationResult, Workflow, WorkflowSource};
use rune::{Color, Cursor, El, ScrollSpec, col, el, icon, row, spacer, text};
use rune_kit::TextInput;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Latest<'a> {
    pub takes: HashMap<&'a str, &'a GenerationResult>,
    pub favorites: HashMap<&'a str, &'a GenerationResult>,
}

/// Width of the chooser's body by the docked panel: with the card padding, its 340.
pub const BODY_W: f32 = 312.0;
/// Width of the chooser's body from the prompt bar, where long names have more room.
pub const BODY_W_WIDE: f32 = 392.0;
/// Side of a workflow's picture in the list.
const THUMB: f32 = 36.0;

/// The model file a workflow loads, read from its loader node without building controls.
/// It follows the same priority as the workflow's capabilities and model control: a
/// checkpoint, then a diffusion model, then any `model_name`, so a Krea graph with an
/// upscale loader still names its generator. An upscale-only graph names its upscaler.
pub fn model_file(w: &Workflow) -> Option<&str> {
    ["ckpt_name", "unet_name", "model_name"]
        .into_iter()
        .find_map(|key| w.prompt.values().find_map(|node| node.inputs.get(key)?.as_str()))
}

/// The short line under a workflow's name: the kind of model, the file it loads, and
/// whether it is a recipe or built in.
pub fn detail_line(s: &StudioApp, w: &Workflow) -> String {
    let mut parts: Vec<String> = Vec::new();
    let family = s.capabilities(w).family;
    if family != comfy_core::capabilities::ModelFamily::Unknown {
        parts.push(comfy_core::models::profile(family).name.to_string());
    }
    if let Some(file) = model_file(w) {
        let short = shorten_model_name(file);
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(&short)) {
            parts.push(short);
        }
    }
    match w.source {
        WorkflowSource::Preset => parts.push("Recipe".into()),
        WorkflowSource::Starter => parts.push("Built in".into()),
        _ => {}
    }
    parts.join(" \u{00b7} ")
}

/// The workflows in chooser order: favorites (pinned) in their own order, then the rest
/// in the order the mode lists them. Returns the list and how many lead as favorites.
pub fn ordered<'a>(s: &'a StudioApp) -> (Vec<&'a Workflow>, usize) {
    let choices = s.choices(s.action, s.source.as_deref());
    let mut out: Vec<&Workflow> = s
        .quick_pins
        .iter()
        .filter_map(|id| choices.iter().find(|w| &w.id == id).copied())
        .collect();
    let favorites = out.len();
    out.extend(choices.iter().copied().filter(|w| !s.quick_pins.contains(&w.id)));
    (out, favorites)
}

pub(crate) fn matches(s: &StudioApp, w: &Workflow, query: &str) -> bool {
    query.is_empty()
        || s.preset_name(w).to_lowercase().contains(query)
        || w.name.to_lowercase().contains(query)
        || model_file(w).is_some_and(|m| m.to_lowercase().contains(query))
        || w.prompt.values().any(|node| {
            node.inputs.get("lora_name").and_then(|v| v.as_str()).is_some_and(|file| {
                file.to_lowercase().contains(query)
                    || crate::composer::lora_label(file).to_lowercase().contains(query)
            })
        })
}

/// The first workflow the search shows, for Enter in the search field.
pub fn first_match(s: &StudioApp) -> Option<String> {
    let query = s.chip_search.text.trim().to_lowercase();
    let (list, _) = ordered(s);
    list.into_iter().find(|w| matches(s, w, &query)).map(|w| w.id.clone())
}

/// Keys on a focused workflow row: P pins or unpins it, Alt+Up and Alt+Down move a
/// pinned one. The search field has its own focus, so typing P there still types.
pub(crate) fn row_keys(s: &mut StudioApp, id: &str, ev: &rune::KeyEvent) -> bool {
    use rune::Key;
    let plain = !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    match &ev.key {
        Key::Text(k) if plain && k.eq_ignore_ascii_case("p") => {
            s.toggle_quick_pin(id);
            true
        }
        Key::Up | Key::Down if ev.mods.alt && s.quick_pins.iter().any(|p| p == id) => {
            s.move_quick_pin(id, if ev.key == Key::Up { -1 } else { 1 });
            true
        }
        _ => false,
    }
}

fn pick(s: &mut StudioApp, id: &str) {
    s.pick_workflow(id);
    s.chip_search.replace_text("");
    s.open_chip = None;
    s.chip_anchor = None;
}

/// The newest still take of each workflow, by workflow name, in one pass. Demo takes are
/// stand-ins and never cover a workflow.
pub(crate) fn latest_takes(s: &StudioApp) -> Latest<'_> {
    let mut map = Latest::default();
    for r in s.results.iter() {
        if !preset_art::is_cover_take(r) || s.missing_files.contains(&r.id) {
            continue;
        }
        let slot = map.takes.entry(r.workflow.as_str()).or_insert(r);
        if r.created > slot.created {
            *slot = r;
        }
        if s.favorites.contains(&r.id) {
            let slot = map.favorites.entry(r.workflow.as_str()).or_insert(r);
            if r.created > slot.created {
                *slot = r;
            }
        }
    }
    map
}

/// A saved choice wins while available. Otherwise the server's comparison picture
/// stays in place as history changes. Workflows without one keep the usual fallback.
pub(crate) fn cover_of<'a>(
    s: &'a StudioApp,
    w: &Workflow,
    latest: &Latest<'a>,
) -> Option<Cover<'a>> {
    let newest = latest.takes.get(w.name.as_str()).copied();
    let favorite = latest.favorites.get(w.name.as_str()).copied();
    let picked = match s.workflow_covers.get(&w.id).map(String::as_str) {
        Some(preset_art::BUNDLED) => return Some(Cover::Drawn(preset_art::art_for(&w.id))),
        Some(preset_art::LATEST) => newest,
        Some(id) => s.take(id).filter(|r| preset_art::is_cover_take(r) && !s.missing_files.contains(id)),
        None => None,
    };
    if let Some(take) = picked {
        return Some(Cover::Take(take));
    }
    if let Some(pixels) = s.comparison_covers.get(s.project_server(), w) {
        return Some(Cover::Comparison(pixels));
    }
    if let Some(take) = favorite.or(newest) {
        return Some(Cover::Take(take));
    }
    (w.source == WorkflowSource::Starter).then(|| Cover::Drawn(preset_art::art_for(&w.id)))
}

fn thumb(s: &StudioApp, t: &StudioTheme, w: &Workflow, latest: &Latest<'_>) -> El {
    let frame = el()
        .size(THUMB, THUMB)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(t.p.well)
        .a11y_hidden();
    match cover_of(s, w, latest) {
        Some(Cover::Comparison(pixels)) => frame.pixels_fit(pixels, rune::SurfaceFit::Fit),
        Some(Cover::Take(r)) => {
            let rid = r.id.clone();
            let holder = format!("wf-chooser-{}", w.id);
            frame.child(
                crate::compare::media(s, r, t, rune::SurfaceFit::Fit)
                    .w_full()
                    .h_full()
                    .on_visible(move |s: &mut StudioApp, on, _| {
                        s.set_image_visible(&rid, &holder, on);
                        if on {
                            s.ensure_result_asset_loaded(&rid);
                        }
                    }),
            )
        }
        Some(Cover::Drawn(name)) => match s.preset_art_image(name) {
            Some(img) => frame.pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            None => frame,
        },
        None => {
            let initial = s
                .preset_name(w)
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            frame
                .center()
                .child(text(initial).font(Type::LABEL).color(t.p.faint))
        }
    }
}

/// The chooser's body, for the chip popover.
pub fn body(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let query = s.chip_search.text.trim().to_lowercase();
    let (list, favorites) = ordered(s);
    let latest = latest_takes(s);
    let pins = s.quick_pins.len();

    let search = TextInput::new(&s.chip_search)
        .placeholder("Search workflows")
        .width(None)
        .on_edit(|s: &mut StudioApp| &mut s.chip_search)
        .on_key(crate::composer::field_escape)
        .on_submit(|s: &mut StudioApp, _| {
            if let Some(id) = first_match(s) {
                pick(s, &id);
            }
        })
        .build(k)
        .key("workflow-search");

    let mut rows = col().w_full().gap(2.0);
    let mut shown = 0usize;
    for (i, w) in list.iter().enumerate() {
        if !matches(s, w, &query) {
            continue;
        }
        if query.is_empty() && favorites > 0 && (i == 0 || i == favorites) {
            rows = rows.child(
                text(if i == 0 { "Pinned" } else { "All workflows" })
                    .font(Type::SECTION)
                    .color(t.p.faint)
                    .px(8.0)
                    .pt(if i == 0 { 2.0 } else { 8.0 })
                    .pb(2.0),
            );
        }
        shown += 1;
        let active = w.id == s.active_workflow_id;
        let name = s.preset_name(w);
        let detail = detail_line(s, w);
        let pin_at = s.quick_pins.iter().position(|p| p == &w.id);
        let pinned = pin_at.is_some();
        let (id_pick, id_pin, id_key) = (w.id.clone(), w.id.clone(), w.id.clone());
        let star = row()
            .key(format!("quick-pin-{}", w.id))
            .role("button")
            .label(if pinned { format!("Unpin {name}") } else { format!("Pin {name}") })
            .help(format!("{} (P)", if pinned { "Unpin" } else { "Pin" }))
            .checked(pinned)
            .focusable(false)
            .size(26.0, 26.0)
            .center()
            .radius(8.0)
            .cursor(Cursor::Pointer)
            .hover(t.p.hover)
            .on_press(move |s: &mut StudioApp| s.toggle_quick_pin(&id_pin))
            .child(
                icon(if pinned { &icons::PIN_ON } else { &icons::PIN }, 13.0)
                    .color(if pinned { t.p.accent_text } else { t.p.faint }),
            );
        let mut line = row()
            .key(format!("preset-{}", w.id))
            .role("menuitemradio")
            .label(format!("{name}, {detail}"))
            .checked(active)
            .focusable(true)
            .focus_selected(active)
            .press_on_return()
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .w_full()
            .h(48.0)
            .pl(6.0)
            .pr(4.0)
            .gap(8.0)
            .center_y()
            .radius(10.0)
            .cursor(Cursor::Pointer)
            .fill(if active { t.p.accent_bg } else { Color::TRANSPARENT })
            .hover(if active { t.p.accent_bg } else { t.p.hover })
            .on_press(move |s: &mut StudioApp| pick(s, &id_pick))
            // The pin and reorder buttons stay out of the Up and Down walk, so the
            // focused row takes their keys: P pins or unpins, Alt+Up and Alt+Down move
            // a pinned workflow.
            .on_key(move |s: &mut StudioApp, ev, _| row_keys(s, &id_key, ev))
            .child(thumb(s, t, w, &latest))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(name.clone())
                            .font(Type::LABEL)
                            .color(if active { t.p.accent_text } else { t.p.ink })
                            .truncate(),
                    )
                    .child(text(detail).font(Type::SMALL).color(t.p.muted).truncate()),
            );
        // Favorites can be reordered; the order is the one Mod+[ and Mod+] step through.
        if let Some(at) = pin_at
            && query.is_empty()
        {
            let arrow = |key: String, label: &str, glyph: &'static rune::Icon, enabled: bool, delta: isize, id: String| {
                let b = row()
                    .key(key)
                    .role("button")
                    .label(label.to_string())
                    .focusable(false)
                    .size(18.0, 26.0)
                    .center()
                    .radius(7.0)
                    .child(icon(glyph, 11.0).color(if enabled { t.p.muted } else { t.p.line_strong }));
                if enabled {
                    b.cursor(Cursor::Pointer)
                        .hover(t.p.hover)
                        .on_press(move |s: &mut StudioApp| s.move_quick_pin(&id, delta))
                } else {
                    b.disabled(true)
                }
            };
            line = line
                .child(arrow(
                    format!("quick-pin-left-{}", w.id),
                    "Move up (Alt+Up)",
                    &icons::CHEVRON_UP,
                    at > 0,
                    -1,
                    w.id.clone(),
                ))
                .child(arrow(
                    format!("quick-pin-right-{}", w.id),
                    "Move down (Alt+Down)",
                    &icons::CHEVRON_DOWN,
                    at + 1 < pins,
                    1,
                    w.id.clone(),
                ));
        }
        rows = rows.child(line.child(star));
    }
    if shown == 0 {
        rows = rows.child(
            text(if list.is_empty() {
                format!("Nothing on this server can {} yet.", s.action.label().to_lowercase())
            } else {
                "No workflow matches".to_string()
            })
            .font(Type::SMALL)
            .color(t.p.muted)
            .px(8.0)
            .py(6.0),
        );
    }
    // Built-in workflows that need something first, dimmed with what they need.
    if query.is_empty() && (!s.action.needs_source() || !list.is_empty()) {
        let blocked = s.blocked_starters(s.action);
        if !blocked.is_empty() {
            rows = rows.child(
                text("Needs setup")
                    .font(Type::SECTION)
                    .color(t.p.faint)
                    .px(8.0)
                    .pt(8.0)
                    .pb(2.0),
            );
        }
        for (w, why) in blocked.into_iter().take(4) {
            rows = rows.child(
                col()
                    .key(format!("preset-blocked-{}", w.id))
                    .w_full()
                    .px(8.0)
                    .py(5.0)
                    .gap(1.0)
                    .child(text(s.preset_name(w)).font(Type::LABEL).color(t.p.faint))
                    .child(text(why).font(Type::SMALL).color(t.p.faint).truncate()),
            );
        }
    }

    col()
        .key("workflow-chooser")
        .w(if s.chip_anchor.as_deref() == Some("panel-workflow") { BODY_W } else { BODY_W_WIDE })
        .gap(8.0)
        .child(search)
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .max_h(360.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .role("menu")
                .label("Workflows")
                .focus_group()
                .child(rows),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(ui::button(
                    "Edit in graph",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| s.open_composer_in_graph(),
                ))
                .child(spacer())
                .child(ui::button(
                    "All workflows",
                    ui::ButtonVariant::Ghost,
                    ui::ButtonSize::Sm,
                    false,
                    t,
                    |s: &mut StudioApp| {
                        s.page = crate::state::Page::Workflows;
                        s.open_chip = None
                    },
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_line_reads_the_loader_without_controls() {
        let starters = comfy_core::workflows::starter_workflows();
        let with_model = starters.iter().filter(|w| model_file(w).is_some()).count();
        assert!(with_model > 0, "a built-in workflow loads a model file");
    }

    fn krea_like() -> Workflow {
        let mut w = comfy_core::workflows::starter_workflows().remove(0);
        w.prompt = serde_json::from_value(serde_json::json!({
            "3": {"class_type": "UNETLoader", "inputs": {"unet_name": "sick_ollie_krea2_mxfp8.safetensors", "weight_dtype": "default"}},
            "11": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}}
        }))
        .unwrap();
        w
    }

    /// Node 11 sorts before node 3 as text; the generator still wins over the upscaler.
    #[test]
    fn the_model_line_names_the_generator_before_an_upscaler() {
        let w = krea_like();
        assert_eq!(model_file(&w), Some("sick_ollie_krea2_mxfp8.safetensors"));
        let caps = comfy_core::capabilities::classify(&w.prompt);
        assert_eq!(
            caps.family,
            comfy_core::capabilities::model_family("sick_ollie_krea2_mxfp8.safetensors"),
            "the chooser and capabilities agree on the model"
        );
    }

    #[test]
    fn an_upscale_only_graph_names_its_upscaler() {
        let mut w = krea_like();
        w.prompt.remove("3");
        assert_eq!(model_file(&w), Some("RealESRGAN_x4plus_anime_6B.pth"));
    }

    #[test]
    fn search_finds_the_generator_file() {
        let mut s = StudioApp::init();
        let mut w = krea_like();
        w.id = "krea-search".into();
        w.name = "Split passes".into();
        s.workflows.push(w.clone());
        assert!(matches(&s, &w, "krea2"));
        assert!(detail_line(&s, &w).to_lowercase().contains("krea2"), "{}", detail_line(&s, &w));
        assert!(!detail_line(&s, &w).to_lowercase().contains("realesrgan"));
    }
}
