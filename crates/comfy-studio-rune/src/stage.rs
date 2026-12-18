use crate::icons;
use crate::state::StudioApp;
use crate::theme::{StudioTheme, Type};
use crate::ui;
use crate::viewer::open_fullscreen_viewer;
use comfy_core::types::ActionKind;
use comfy_core::types::{GenerationResult, Prompt};
use rune::{
    Color, Cursor, El, SurfaceFit, Tx, col, el, icon, row, spacer, text,
};

/// Narrowest feed tile. The column count follows the pane width, so a 920 px pane
/// gets three columns, 1440 gets five and 2560 tops out at eight.
const MIN_TILE: f32 = 236.0;
const GAP: f32 = 12.0;
pub const SIDE_PAD: f32 = 24.0;
const MAX_COLUMNS: usize = 8;
const TILE_RADIUS: f32 = 14.0;

/// New tiles rise a few points and fade in, the way a print settles on a table.
pub fn tile_entrance() -> rune::Transition {
    rune::Transition::offset(0., 10.)
        .combined(rune::Transition::scale(0.97))
        .combined(rune::Transition::opacity())
}

/// A finished picture comes into focus: it starts soft and a touch large, then
/// settles sharp, so the moment it lands reads as a reveal rather than a swap.
pub fn art_reveal() -> rune::Transition {
    rune::Transition::blur(4.)
        .combined(rune::Transition::scale(1.04))
        .combined(rune::Transition::opacity())
}
/// The width the first frame assumes before any element has been laid out.
const DEFAULT_PANE: f32 = 1440.0;

/// Lay `items` (newest first) in rows that read left to right and then down. Each row
/// keeps its pictures' shapes at one shared height and fills the pane's width; a short
/// last row stays left aligned. `width` is the pane's width,
/// `columns` how many square tiles a row holds, and the aspects are width over height.
pub fn justified_rows(
    key: &str,
    width: f32,
    columns: usize,
    bottom_pad: f32,
    items: Vec<(El, f32)>,
) -> El {
    let inner = (width - SIDE_PAD * 2.0).max(MIN_TILE);
    let aspects: Vec<f32> = items.iter().map(|(_, a)| sane_aspect(*a)).collect();
    let rows = row_breaks(&aspects, inner, columns);
    let mut grid = col()
        .key(key.to_string())
        .w_full()
        .gap(GAP)
        .px(SIDE_PAD)
        .pt(4.0)
        .pb(bottom_pad);
    let mut items = items.into_iter();
    for (n, height) in rows {
        let mut line = row().w_full().items_start().gap(GAP);
        for (item, aspect) in items.by_ref().take(n) {
            line = line.child(el().w(sane_aspect(aspect) * height).min_w(0.0).child(item));
        }
        grid = grid.child(line);
    }
    grid
}

/// How many items each row takes, and its height. A row closes once its items, at the
/// height that fills `inner`, are no taller than a square tile; that height is used. A nearly full
/// last row can grow by up to a quarter to reach the trailing edge.
pub fn row_breaks(aspects: &[f32], inner: f32, columns: usize) -> Vec<(usize, f32)> {
    let columns = columns.clamp(1, MAX_COLUMNS);
    let target = (inner - GAP * (columns - 1) as f32) / columns as f32;
    let mut rows = Vec::new();
    let (mut n, mut sum) = (0usize, 0.0f32);
    for a in aspects {
        n += 1;
        sum += sane_aspect(*a);
        let fit = (inner - GAP * (n - 1) as f32) / sum;
        if fit <= target {
            rows.push((n, fit));
            (n, sum) = (0, 0.0);
        }
    }
    if n > 0 {
        // Finish a nearly full row without enlarging a lone portrait into a poster.
        let fit = (inner - GAP * (n - 1) as f32) / sum;
        rows.push((n, if fit <= target * 1.25 { fit } else { target }));
    }
    rows
}

/// The ratio a take's tile is drawn at.
pub fn tile_aspect(r: &GenerationResult) -> f32 {
    sane_aspect(recorded_aspect(r).unwrap_or(1.0))
}

pub fn column_count(width: f32) -> usize {
    let inner = (width - SIDE_PAD * 2.0).max(MIN_TILE);
    (((inner + GAP) / (MIN_TILE + GAP)).floor() as usize).clamp(1, MAX_COLUMNS)
}

fn memo_layout_width(key: &str) -> Option<f32> {
    rune::memo::layout_with(key, |[_, _, w, _]| w)
}

pub fn build_result_tile(
    s: &StudioApp,
    t: &StudioTheme,
    r: &GenerationResult,
    selected: bool,
    reduced_motion: bool,
    available: &[bool; 5],
) -> El {
    let key = format!("filmstrip-{}", r.prompt_id);
    let build = || result_tile(s, t, r, selected, reduced_motion, available);
    // Players and animated progress can change without a take mutation. Static
    // tiles depend only on their media handle, metadata and the visible controls.
    if r.animated {
        return build().key(key);
    }
    let version = (
        s.takes_revision,
        t.dark,
        selected,
        reduced_motion,
        available,
        s.eligible_source(r),
        s.tray().iter().position(|id| id == &r.id),
        s.favorites.contains(&r.id),
        s.missing_files.contains(&r.id),
        s.result_images.get(&r.id).map(rune::Image::id),
        // The viewer borrows the picture (see `matched_if` below).
        s.viewer_fullscreen,
        memo_layout_width("image-well")
            .unwrap_or(DEFAULT_PANE)
            .to_bits(),
    );
    rune::memo(format!("take-tile-{}", r.id), version, build).key(key)
}
fn result_tile(
    s: &StudioApp,
    t: &StudioTheme,
    r: &GenerationResult,
    selected: bool,
    reduced_motion: bool,
    _available: &[bool; 5],
) -> El {
    let aspect = recorded_aspect(r).unwrap_or(1.);
    if s.missing_files.contains(&r.id) {
        let id = r.id.clone();
        return col()
            .w_full()
            .aspect_ratio(aspect)
            .center()
            .gap(8.)
            .fill(t.p.well)
            .radius(12.)
            .child(text("File missing").font(Type::LABEL).color(t.p.muted))
            .child(ui::button(
                "Remove from project",
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Sm,
                false,
                t,
                move |s: &mut StudioApp| s.remove_local_take(&id),
            ));
    }
    let width = memo_layout_width("image-well").unwrap_or(DEFAULT_PANE);
    let cols = column_count(width);
    let narrow = (width - 2. * SIDE_PAD - (cols - 1) as f32 * GAP) / (cols as f32) < 320.;
    let mut buttons = row().gap(4.);
    for (a, g, key) in [
        (ActionKind::Vary, &icons::VARY, "tile-vary"),
        (ActionKind::Edit, &icons::EDIT, "tile-edit"),
        (ActionKind::Animate, &icons::ANIMATE, "tile-animate"),
    ] {
        if r.animated {
            continue;
        }
        let id = r.id.clone();
        let blocker = s.action_blocker(a, r);
        let mut pill = ui::media_pill(
            g,
            a.label(),
            narrow,
            blocker.is_some(),
            t,
            move |s: &mut StudioApp| s.arm_action(a, &id, true),
        );
        if let Some(why) = blocker {
            pill = pill.help(why);
        }
        buttons = buttons.child(with_key(pill, selected, key));
    }
    let id = r.id.clone();
    if !r.prompt.is_empty() {
        buttons = buttons.child(with_key(
            ui::media_pill(
                &icons::RERUN,
                "Rerun",
                narrow,
                false,
                t,
                move |s: &mut StudioApp| s.rerun(&id),
            ),
            selected,
            "tile-rerun",
        ))
    }
    let id = r.id.clone();
    buttons = buttons.child(with_key(
        ui::media_pill(
            &icons::MORE,
            "More",
            true,
            false,
            t,
            move |s: &mut StudioApp, tx: &mut Tx| {
                open_tile_menu(s, &id, "tile-more".into(), tx);
            },
        ),
        selected,
        "tile-more",
    ));
    let id = r.id.clone();
    let fav = s.favorites.contains(&id);
    let mut top = row().gap(4.).child(with_key(
        ui::media_pill(
            if fav { &icons::STAR } else { &icons::STAR_OFF },
            "Favorite",
            true,
            false,
            t,
            move |s: &mut StudioApp| s.toggle_favorite(&id),
        ),
        selected,
        "tile-favorite",
    ));
    let id = r.id.clone();
    top = top.child(with_key(
        ui::media_pill(
            &icons::COMPARE,
            "Compare",
            true,
            false,
            t,
            move |s: &mut StudioApp| s.toggle_compare(&id),
        ),
        selected,
        "tile-compare",
    ));
    let id = r.id.clone();
    top = top.child(with_key(
        ui::media_pill(
            &icons::EXPAND,
            "Detail",
            true,
            false,
            t,
            move |s: &mut StudioApp, tx: &mut Tx| {
                s.select_result(&id);
                open_fullscreen_viewer(s, tx);
            },
        ),
        selected,
        "tile-detail",
    ));
    // Nothing sits on a picture until the pointer does. Then a soft scrim rises from the
    // bottom with what you can make from it, and three small tools sit top right.
    let overlay = col()
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .padding(8.)
        .group_opacity(0., 1.)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0., Color::TRANSPARENT),
                (0.55, Color::TRANSPARENT),
                (1., t.p.scrim_bottom),
            ],
        )
        .child(row().w_full().justify_end().child(top))
        .child(spacer())
        .child(with_key(buttons, selected, "image-actions"));
    let mut badges = row().absolute(8., 8.).gap(4.);
    let mut progress = None;
    if r.animated {
        let duration = r.frame_count.unwrap_or(0) as f32 / r.frame_rate.unwrap_or(24.);
        let frame = s
            .players
            .get(&r.id)
            .filter(|p| p.is_playing())
            .map(|p| (p.time() * r.frame_rate.unwrap_or(24.) as f64) as usize + 1)
            .or_else(|| {
                s.demo_group
                    .contains(&r.id)
                    .then(|| s.demo_frame % r.frame_count.unwrap_or(24).max(1) as usize + 1)
            });
        progress = frame.map(|i| i as f32 / r.frame_count.unwrap_or(24).max(1) as f32);
        badges = badges.child(ui::media_badge(
            &frame.map_or_else(
                || format!("▶ {duration:.1} s"),
                |i| format!("{i} / {}", r.frame_count.unwrap_or(0)),
            ),
            None,
            t,
        ))
    }
    let mut frame = el()
        .role("button")
        .label(r.title.clone())
        .w_full()
        .aspect_ratio(sane_aspect(aspect))
        .radius(TILE_RADIUS)
        .clip_rounded(TILE_RADIUS)
        .fill(t.p.well)
        .hover_group()
        .cursor(Cursor::Pointer)
        .press_scale(0.985)
        .transition(tile_entrance())
        .child(with_key(
            crate::compare::media(s, r, t, SurfaceFit::Fill)
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .transition(art_reveal())
                .matched_if(!s.viewer_fullscreen, format!("art-{}", r.id)),
            selected,
            // While the viewer holds the picture the tile's copy is a new element, so
            // the viewer's picture can fly out of the old one and back into the next.
            if s.viewer_fullscreen {
                "stage-artwork-lent"
            } else {
                "stage-artwork"
            },
        ))
        .child(overlay)
        .child(badges);
    // The ring marks the picture the prompt bar is working from, not the last one clicked.
    if s.source.as_deref() == Some(r.id.as_str()) {
        frame = frame.child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .radius(TILE_RADIUS)
                .border(2., t.p.accent_text)
                .a11y_hidden(),
        );
    }
    if let Some(f) = progress {
        frame = frame.child(
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(3.)
                .fill(t.p.glass.alpha(0.4))
                .child(
                    el().w_frac(f.clamp(0., 1.))
                        .h_full()
                        .fill(t.p.media_progress),
                ),
        )
    }
    if let Some(i) = s.tray().iter().position(|id| id == &r.id) {
        frame = frame.child(crate::compare::tag(t, i).pin(None, Some(42.), Some(8.), None))
    }
    if fav {
        frame = frame.child(
            el().pin(None, Some(8.), Some(8.), None)
                .size(24., 24.)
                .radius(12.)
                .center()
                .fill(t.p.glass)
                .group_opacity(1., 0.)
                .child(icon(&icons::STAR, 14.).color(t.p.media_favorite)),
        )
    }
    let id = r.id.clone();
    let twice = id.clone();
    let hover = id.clone();
    let video = r.media == comfy_core::types::MediaKind::Video;
    if video {
        frame = frame.on_hover_change(move |s: &mut StudioApp, on, _| {
            if !s.viewer_fullscreen && s.compare_view.is_none() {
                s.clip_hover(&hover, on, reduced_motion)
            }
        });
    }
    {
        let visible_id = id.clone();
        frame = frame.on_visible(move |s: &mut StudioApp, on, _| {
            s.set_image_visible(&visible_id, "stage", on);
            if on {
                // Scrolling back to a tile that gave up gives it a fresh set of tries.
                if s.asset_retry.get(&visible_id).is_some_and(|r| r.0 >= 5) {
                    s.asset_retry.remove(&visible_id);
                }
                s.ensure_result_asset_loaded(&visible_id);
                if video && s.players.len() < 4 && s.clip_paths.contains_key(&visible_id) {
                    s.activate_player(&visible_id, false);
                }
            } else if video {
                s.release_hidden_player(&visible_id);
            }
        });
    }
    let menu_id = id.clone();
    frame
        // A right-click (or control-click) opens the same menu as the More button, where
        // the pointer is, as a picture in Finder or Photos does.
        .on_secondary_press(move |s: &mut StudioApp, at: rune::PointerPress, tx: &mut Tx| {
            open_tile_menu(s, &menu_id, at.into(), tx)
        })
        // One press opens the picture; there is no select-then-open.
        .on_press(move |s: &mut StudioApp, tx: &mut Tx| {
            s.select_result(&id);
            open_fullscreen_viewer(s, tx)
        })
        .on_double_press(move |s: &mut StudioApp, tx: &mut Tx| {
            s.select_result(&twice);
            open_fullscreen_viewer(s, tx)
        })
}

fn with_key(el: El, keyed: bool, key: &'static str) -> El {
    if keyed { el.key(key) } else { el }
}

/// The take's shape: its recorded size, else the size its prompt asked for. Without
/// either a tile starts square and takes its real shape once the picture decodes.
fn recorded_aspect(res: &GenerationResult) -> Option<f32> {
    res.dimensions
        .filter(|d| d.width > 0 && d.height > 0)
        .map(|d| d.width as f32 / d.height as f32)
        .or_else(|| prompt_aspect(&res.prompt))
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.05 && aspect < 20.0 {
        // Panoramas and tall strips are cropped to a tile that still fits its controls.
        aspect.clamp(0.45, 2.4)
    } else {
        1.0
    }
}

fn prompt_aspect(prompt: &Prompt) -> Option<f32> {
    for node in prompt.values() {
        let w = node.inputs.get("width").and_then(|v| v.as_f64());
        let h = node.inputs.get("height").and_then(|v| v.as_f64());
        if let (Some(w), Some(h)) = (w, h)
            && w > 0.0
            && h > 0.0
        {
            return Some(sane_aspect(w as f32 / h as f32));
        }
    }
    None
}

/// What a take's More menu offers, in order, each with whether it can run now. Upscale has
/// no place on a clip, Delete none on a take this app can't remove.
pub fn tile_menu_entries(s: &StudioApp, r: &GenerationResult) -> Vec<(&'static str, bool)> {
    let mut out = Vec::new();
    for name in [
        "Upscale",
        "Reuse",
        "Prompt only",
        "Copy prompt",
        "Open in graph",
        "Use as workflow cover",
        "Delete",
    ] {
        if name == "Delete" && !s.can_delete_result(r) || name == "Upscale" && r.animated {
            continue;
        }
        // A still from a workflow that is still loaded can stand for it on Workflows.
        if name == "Use as workflow cover"
            && (r.animated
                || r.media != comfy_core::types::MediaKind::Image
                || crate::preset_art::workflow_of(s, r).is_none())
        {
            continue;
        }
        let enabled = name != "Upscale" || !s.choices(ActionKind::Upscale, Some(&r.id)).is_empty();
        out.push((name, enabled));
    }
    out
}

/// Run a More menu choice on the take `id`.
pub fn run_tile_menu(s: &mut StudioApp, id: &str, name: &str) {
    s.tile_menu = None;
    match name {
        "Upscale" => s.arm_action(ActionKind::Upscale, id, true),
        "Reuse" => s.reuse_result_all(id),
        "Prompt only" => s.reuse_result_prompt(id),
        "Copy prompt" => s.copy_result_prompt(id),
        "Open in graph" => s.open_result_in_graph(id),
        "Use as workflow cover" => {
            let workflow = s
                .results
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| crate::preset_art::workflow_of(s, r))
                .map(|w| w.id.clone());
            if let Some(w) = workflow {
                s.workflow_covers.insert(w, id.to_string());
                s.save_settings();
            }
        }
        "Delete" => s.delete_confirm_id = Some(id.to_string()),
        _ => {}
    }
}

/// Open a take's More menu: the system's own menu where there is one (macOS, Windows), at
/// `anchor`, else the app's drawn menu under the More button.
pub fn open_tile_menu(s: &mut StudioApp, id: &str, anchor: rune::PopupAnchor, tx: &mut Tx) {
    s.select_result(id);
    let Some(r) = s.results.iter().find(|r| r.id == id) else {
        return;
    };
    if !rune::popup_menu_supported() {
        s.tile_menu = Some(id.to_string());
        return;
    }
    let mut menu = rune::PopupMenu::new();
    for (name, enabled) in tile_menu_entries(s, r) {
        if name == "Delete" {
            menu = menu.separator();
        }
        menu = menu.item(rune::PopupItem::new(name, name).enabled(enabled));
    }
    let id = id.to_string();
    tx.popup_menu(menu, anchor, move |s: &mut StudioApp, picked, _| {
        if let Some(name) = picked {
            run_tile_menu(s, &id, name)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{GAP, column_count, row_breaks};

    #[test]
    fn rows_fill_the_width_in_order_and_the_last_keeps_the_tile_height() {
        // 1000 points, four squares a row.
        let inner = 1000.0;
        let target = (inner - GAP * 3.0) / 4.0;
        let rows = row_breaks(&[0.75, 0.75, 0.75, 0.75, 0.75, 0.75, 1.0, 1.0], inner, 4);
        let counts: Vec<usize> = rows.iter().map(|r| r.0).collect();
        assert_eq!(counts, [6, 2]);
        // Six portraits fill the first row exactly, at a height no taller than a square.
        let (n, h) = rows[0];
        assert!(h <= target);
        assert!((0.75 * h * n as f32 + GAP * (n - 1) as f32 - inner).abs() < 0.01);
        assert_eq!(rows[1].1, target);
    }

    #[test]
    fn a_nearly_full_last_row_uses_the_whole_width() {
        let rows = row_breaks(&[0.7; 6], 1320.0, 5);
        assert_eq!(rows.len(), 1);
        assert!((rows[0].1 * 4.2 + GAP * 5.0 - 1320.0).abs() < 0.01);
    }

    #[test]
    fn every_picture_gets_a_place_in_a_row() {
        let older = [1.0, 0.66, 1.5, 1.0, 0.75, 1.0];
        let mut newer = vec![0.75];
        newer.extend(older);
        let total = |rows: &[(usize, f32)]| rows.iter().map(|r| r.0).sum::<usize>();
        assert_eq!(total(&row_breaks(&older, 1200.0, 5)), older.len());
        assert_eq!(total(&row_breaks(&newer, 1200.0, 5)), newer.len());
    }

    #[test]
    fn feed_columns_follow_the_pane_width() {
        assert_eq!(column_count(300.0), 1);
        assert_eq!(column_count(864.0), 3);
        assert_eq!(column_count(1384.0), 5);
        assert_eq!(column_count(2504.0), 8);
    }
}

pub(crate) trait MatchedIf {
    fn matched_if(self, on: bool, id: String) -> Self;
}

impl MatchedIf for El {
    /// A shared-element id only while `on`: the tile hands its picture to the viewer.
    fn matched_if(self, on: bool, id: String) -> Self {
        if on { self.matched(id) } else { self }
    }
}
