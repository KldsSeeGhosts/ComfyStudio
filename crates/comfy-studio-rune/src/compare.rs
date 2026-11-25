use crate::{
    icons,
    state::{Page, StudioApp},
    theme::{StudioTheme, Type},
    ui::{self, ButtonSize::*, ButtonVariant::*},
};
use comfy_core::{
    capabilities::take_params,
    types::{ActionKind, GenerationResult},
};
use rune::{Align, Cursor, El, ScrollSpec, Side, SurfaceFit, col, el, icon, row, spacer, text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Side,
    Split,
    Toggle,
}
pub struct CompareView {
    pub mode: Mode,
    pub a: usize,
    pub b: usize,
    pub split: f32,
    pub show_b: bool,
    pub toggle_extra: Option<usize>,
    pub space_held: bool,
    pub diff_only: bool,
    pub stage: [f32; 2],
    dragging: bool,
    clip_offset: rune::Live<[f32; 2]>,
    image_offset: rune::Live<[f32; 2]>,
}
impl CompareView {
    fn showing(&self) -> usize {
        if self.space_held {
            if self.show_b { self.a } else { self.b }
        } else {
            self.toggle_extra
                .unwrap_or(if self.show_b { self.b } else { self.a })
        }
    }
    fn pick(&mut self, index: usize) {
        self.show_b = index == self.b;
        self.toggle_extra = (index != self.a && index != self.b).then_some(index);
    }
    pub fn press(&mut self, key: &rune::Key, n: usize) -> bool {
        use rune::Key;
        match (self.mode, key) {
            (Mode::Split, Key::Left) => self.split = (self.split - 0.02).max(0.02),
            (Mode::Split, Key::Right) => self.split = (self.split + 0.02).min(0.98),
            (Mode::Toggle, Key::Text(v)) if v == " " => self.space_held = true,
            (Mode::Toggle, Key::Text(v)) => {
                let Some(i) = v.parse::<usize>().ok().filter(|i| (1..=n).contains(i)) else {
                    return false;
                };
                self.pick(i - 1);
            }
            (Mode::Toggle, Key::Left) => self.pick(self.showing().saturating_sub(1)),
            (Mode::Toggle, Key::Right) => self.pick((self.showing() + 1).min(n.saturating_sub(1))),
            _ => return false,
        }
        true
    }
}
fn ratio(r: &GenerationResult) -> f32 {
    r.dimensions
        .map_or(1., |d| d.width as f32 / d.height.max(1) as f32)
}
pub fn open(s: &mut StudioApp) {
    if s.tray().len() < 2 {
        return;
    }
    s.stop_playback();
    let takes = takes(s);
    if takes.len() < 2 {
        return;
    }
    let a = takes[0];
    let b = takes[1];
    let mode = if !a.animated && !b.animated && (ratio(a) / ratio(b) - 1.).abs() <= 0.02 {
        Mode::Split
    } else {
        Mode::Side
    };
    s.compare_view = Some(CompareView {
        mode,
        a: 0,
        b: 1,
        split: 0.5,
        show_b: false,
        toggle_extra: None,
        space_held: false,
        diff_only: false,
        stage: [0., 0.],
        dragging: false,
        clip_offset: rune::Live::new([0., 0.]),
        image_offset: rune::Live::new([0., 0.]),
    });
    for id in s.tray().to_vec() {
        s.ensure_result_asset_loaded(&id);
        if s.clip_paths.contains_key(&id) {
            s.activate_player(&id, false)
        }
    }
}
pub fn close(s: &mut StudioApp) {
    s.compare_view = None;
    s.stop_playback();
}
/// The Action row value: "Vary of <parent title>", or the bare action when the parent
/// take is not loaded. Never shows the parent's raw id.
pub fn action_label(s: &StudioApp, r: &GenerationResult) -> String {
    let action = r.action.label();
    let parent = r.parent.as_deref().and_then(|id| s.take(id)).and_then(|p| {
        let title = p.title.trim();
        if !title.is_empty() {
            return Some(title.to_string());
        }
        std::path::Path::new(&p.asset.filename)
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    });
    match parent {
        Some(title) => format!("{action} of {title}"),
        None => action.to_string(),
    }
}
fn takes(s: &StudioApp) -> Vec<&GenerationResult> {
    s.tray().iter().filter_map(|id| s.take(id)).collect()
}
pub fn letter(i: usize) -> String {
    ((b'A' + i as u8) as char).to_string()
}
pub fn tag(t: &StudioTheme, i: usize) -> El {
    el().size(20., 20.)
        .radius(6.)
        .center()
        .fill(t.p.accent)
        .child(text(letter(i)).font(Type::NUM_SM).color(t.p.on_accent))
}
pub fn media(s: &StudioApp, r: &GenerationResult, t: &StudioTheme, fit: SurfaceFit) -> El {
    let e = el().fill(t.p.well);
    if let Some(player) = s.players.get(&r.id) {
        if matches!(player.state(), rune::PlayerState::Failed(_)) {
            e.center().child(
                col()
                    .center()
                    .child(icon(&icons::FILM, 20.).color(t.p.muted))
                    .child(
                        text(r.asset.filename.clone())
                            .font(Type::LABEL)
                            .color(t.p.ink),
                    )
                    .child(
                        text("This format cannot play here")
                            .font(Type::SMALL)
                            .color(t.p.muted),
                    ),
            )
        } else {
            e.video(player, fit)
        }
    } else if s.demo_group.contains(&r.id)
        && let Some((_, frame)) = s.demo_frames.get(&r.id)
    {
        e.pixels_fit(frame.pixels(), fit)
    } else if let Some(img) = s.result_images.get(&r.id) {
        e.pixels_fit(img.pixels(), fit)
    } else {
        e.center().child(
            icon(
                if r.animated {
                    &icons::FILM
                } else {
                    &icons::IMAGE
                },
                20.,
            )
            .color(t.p.faint),
        )
    }
}
fn actions(s: &StudioApp, t: &StudioTheme, r: &GenerationResult, i: usize, fill: bool) -> El {
    let mut bar = row();
    if fill {
        bar = bar.min_w(0.).grow(1.)
    }
    let mut bar = bar.flex_wrap().center_y().gap(4.).child(tag(t, i));
    for (k, g, title) in [
        ("fav", &icons::STAR_OFF, "Favorite"),
        ("vary", &icons::VARY, "Vary"),
        ("animate", &icons::ANIMATE, "Animate"),
        ("rerun", &icons::RERUN, "Rerun"),
        ("graph", &icons::GRAPH, "Open in graph"),
    ] {
        if r.animated && matches!(k, "vary" | "animate") {
            continue;
        }
        let id = r.id.clone();
        let active = k == "fav" && s.favorites.contains(&id);
        let disabled = match k {
            "vary" => s.action_blocker(ActionKind::Vary, r).is_some(),
            "animate" => s.action_blocker(ActionKind::Animate, r).is_some(),
            "graph" | "rerun" => r.prompt.is_empty(),
            _ => false,
        };
        let press = move |s: &mut StudioApp| match k {
            "fav" => s.toggle_favorite(&id),
            "vary" if s.viewer_fullscreen => s.arm_action_in_viewer(ActionKind::Vary, &id, true),
            "animate" if s.viewer_fullscreen => {
                s.arm_action_in_viewer(ActionKind::Animate, &id, false)
            }
            "vary" => s.arm_action(ActionKind::Vary, &id, true),
            "animate" => s.arm_action(ActionKind::Animate, &id, false),
            "rerun" => s.rerun(&id),
            _ => {
                if s.viewer_fullscreen {
                    s.close_viewer();
                }
                s.open_result_in_graph(&id);
            }
        };
        let btn = if k == "fav" {
            ui::icon_button(
                if active { &icons::STAR } else { g },
                title,
                active,
                disabled,
                t,
                press,
            )
        } else {
            ui::button_icon(g, title, Ghost, Sm, disabled, t, press)
        };
        bar = bar.child(btn.key(format!("compare-{k}-{}", letter(i))));
    }
    bar
}
pub fn tray(s: &StudioApp, t: &StudioTheme) -> Option<El> {
    let takes = takes(s);
    if takes.is_empty() {
        return None;
    }
    let mut bar = row()
        .key("compare-tray")
        .h(44.)
        .radius(22.)
        .padding(6.)
        .gap(6.)
        .center_y();
    for (i, r) in takes.iter().enumerate() {
        let id = r.id.clone();
        let remove = id.clone();
        bar = bar.child(
            media(s, r, t, SurfaceFit::Fill)
                .key(format!("compare-thumb-{i}"))
                .size(32., 32.)
                .radius(8.)
                .clip_rounded(8.)
                .hover_group()
                .on_press(move |s: &mut StudioApp| s.select_result(&id))
                .child(tag(t, i))
                .child(
                    el().absolute(14., 0.)
                        .size(18., 18.)
                        .radius(9.)
                        .fill(t.p.glass)
                        .group_opacity(0., 1.)
                        .on_press(move |s: &mut StudioApp| s.toggle_compare(&remove))
                        .child(icon(&icons::CLOSE, 14.).color(t.p.glass_ink)),
                ),
        );
    }
    let n = takes.len();
    bar = bar
        .child(
            ui::button(
                &if n == 1 {
                    "Compare".into()
                } else {
                    format!("Compare ({n})")
                },
                Primary,
                Sm,
                n < 2,
                t,
                open,
            )
            .key("compare-open"),
        )
        .child(
            ui::button("Clear", Ghost, Sm, false, t, |s: &mut StudioApp| {
                if let Some(p) = s.projects.iter_mut().find(|p| p.id == s.active_project) {
                    p.compare.clear()
                }
                s.save_project_metadata()
            })
            .key("compare-clear"),
        );
    let bar = t.floating(bar);
    Some(if s.page == Page::Studio {
        bar.anchored("prompt-composer", Side::Top, Align::Center, 10.)
    } else {
        el().pin(Some(0.), None, Some(0.), Some(20.))
            .center()
            .child(bar)
    })
}
pub fn view(s: &StudioApp, t: &StudioTheme, chrome: rune::ChromeInsets) -> Option<El> {
    let v = s.compare_view.as_ref()?;
    let takes = takes(s);
    let a = *takes.get(v.a)?;
    let b = *takes.get(v.b)?;
    let order: Vec<_> = [v.a, v.b]
        .into_iter()
        .chain((0..takes.len()).filter(|i| *i != v.a && *i != v.b))
        .collect();
    let modes = ui::segmented_options(
        &["Side by side", "Split", "Toggle"],
        &[],
        (a.animated || b.animated).then_some((1, "Split works with still images")),
        v.mode as usize,
        t,
        |s: &mut StudioApp, i| {
            if let Some(v) = &mut s.compare_view {
                v.mode = [Mode::Side, Mode::Split, Mode::Toggle][i];
                v.space_held = false
            }
        },
    )
    .key("compare-mode")
    .w(300.);
    let header = row()
        .w_full()
        .h(52.)
        .pl(chrome.leading.max(16.))
        .pr(chrome.trailing.max(16.))
        .center_y()
        .gap(16.)
        .child(text("Compare").font(Type::HEADING).color(t.p.ink))
        .child(modes)
        .child(spacer())
        .child(
            ui::button_icon(
                &icons::SWAP,
                "Swap",
                Ghost,
                Sm,
                false,
                t,
                |s: &mut StudioApp| {
                    if let Some(v) = &mut s.compare_view {
                        std::mem::swap(&mut v.a, &mut v.b)
                    }
                },
            )
            .key("compare-swap"),
        )
        .child(
            ui::icon_button(&icons::CLOSE, "Close compare", false, false, t, close)
                .key("compare-close"),
        );
    let pane = match v.mode {
        Mode::Side => {
            let mut panes = row().w_full().grow(1.).gap(12.);
            for (j, _) in takes.iter().enumerate() {
                let i = if j == 0 {
                    v.a
                } else if j == 1 {
                    v.b
                } else {
                    j
                };
                let r = takes[i];
                panes = panes.child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .center()
                        .gap(8.)
                        .child(
                            media(s, r, t, SurfaceFit::Fit)
                                .aspect_fit(ratio(r))
                                .clip_rounded(16.)
                                .child(tag(t, i)),
                        )
                        .child(actions(s, t, r, i, true)),
                )
            }
            panes
        }
        Mode::Split | Mode::Toggle => {
            let mut stage = el()
                .key("compare-stage")
                .aspect_fit(ratio(a))
                .radius(16.)
                .clip_rounded(16.)
                .fill(t.p.well)
                .on_layout(|s: &mut StudioApp, d| {
                    if let Some(v) = &mut s.compare_view {
                        v.stage = [d[2], d[3]]
                    }
                });
            if v.mode == Mode::Split {
                let front = media(s, a, t, SurfaceFit::Fit).absolute(0., 0.).h_full();
                let mask = el().absolute(0., 0.).h_full().clip_rounded(0.);
                let handle = el().absolute(0., 0.).h_full();
                // During a drag, move a stage-sized clip left and its image right
                // by the same distance. The image stays fixed under the wipe.
                let (mask, handle) = if v.dragging {
                    (
                        mask.w_full()
                            .live_offset(&v.clip_offset)
                            .child(front.w_full().live_offset(&v.image_offset)),
                        handle.w_full().live_offset(&v.clip_offset),
                    )
                } else {
                    (
                        mask.w_frac(v.split).child(front.w_frac(1. / v.split)),
                        handle.w_frac(v.split),
                    )
                };
                stage = stage
                    .child(
                        media(s, b, t, SurfaceFit::Fit)
                            .absolute(0., 0.)
                            .w_full()
                            .h_full(),
                    )
                    .child(mask)
                    .child(
                        handle
                            .child(
                                el().pin(None, Some(0.), Some(-1.), Some(0.))
                                    .w(2.)
                                    .fill(t.p.glass_ink),
                            )
                            .child(
                                el().pin(None, Some(0.), Some(-14.), Some(0.))
                                    .w(28.)
                                    .center()
                                    .child(
                                        el().size(28., 28.)
                                            .radius(14.)
                                            .center()
                                            .fill(t.p.glass_ink)
                                            .child(icon(&icons::SWAP, 14.).color(t.p.well)),
                                    ),
                            ),
                    )
                    .child(tag(t, v.a).absolute(12., 12.))
                    .child(tag(t, v.b).pin(None, Some(12.), Some(12.), None))
                    .child(
                        el().key("compare-wipe")
                            .absolute(0., 0.)
                            .w_full()
                            .h_full()
                            .cursor(Cursor::ResizeColumn)
                            .on_drag(|s: &mut StudioApp, d, tx| {
                                if d.w > 0.
                                    && let Some(v) = &mut s.compare_view
                                {
                                    v.split = (d.x / d.w).clamp(0.02, 0.98);
                                    let offset = (1. - v.split) * d.w;
                                    v.clip_offset.set([-offset, 0.]);
                                    v.image_offset.set([offset, 0.]);
                                    let was_dragging = v.dragging;
                                    v.dragging = !matches!(d.phase, rune::Phase::Up);
                                    if was_dragging && v.dragging {
                                        tx.live_only();
                                    }
                                }
                            }),
                    );
            } else {
                stage = stage.child(
                    media(s, takes[v.showing()], t, SurfaceFit::Fit)
                        .w_full()
                        .h_full(),
                )
            }
            let mut stack = col()
                .grow(1.)
                .min_h(0.)
                .gap(8.)
                .child(el().grow(1.).min_h(0.).w_full().center().child(stage));
            if v.mode == Mode::Toggle {
                stack = stack.child(row().key("compare-toggle").children([v.a, v.b].map(|i| {
                    ui::button(
                        &letter(i),
                        if v.showing() == i { Secondary } else { Ghost },
                        Sm,
                        false,
                        t,
                        move |s: &mut StudioApp| {
                            if let Some(v) = &mut s.compare_view {
                                v.pick(i)
                            }
                        },
                    )
                })))
            }
            // Both bars sit together, centred under the one stage.
            stack.child(
                row().w_full().center().child(
                    row()
                        .gap(24.)
                        .child(actions(s, t, a, v.a, false))
                        .child(actions(s, t, b, v.b, false)),
                ),
            )
        }
    };
    let diff = rune::memo(
        "compare-diff",
        (s.takes_revision, s.tray(), v.a, v.b, v.diff_only, t.dark),
        || {
            let values: Vec<_> = order
                .iter()
                .map(|i| {
                    let r = takes[*i];
                    let mut params = take_params(r);
                    for (k, v) in &mut params {
                        if k == "Action" {
                            *v = action_label(s, r)
                        }
                    }
                    params
                })
                .collect();
            let mut keys = vec![];
            for list in &values {
                for (k, _) in list {
                    if !keys.contains(k) {
                        keys.push(k.clone())
                    }
                }
            }
            let mut diff = col()
                .key("compare-diff")
                .gap(10.)
                .padding(12.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    row()
                        .h(28.)
                        .gap(8.)
                        .center_y()
                        .child(text("Only differences").font(Type::LABEL).color(t.p.ink))
                        .child(
                            ui::switch(v.diff_only, false, t, |s: &mut StudioApp| {
                                if let Some(v) = &mut s.compare_view {
                                    v.diff_only = !v.diff_only
                                }
                            })
                            .label("Only differences")
                            .key("compare-diff-only"),
                        ),
                );
            // Rows inset their content by `ROW_INSET` so the accent bar on changed rows never
            // touches the label; the column header uses the same inset and gaps.
            const ROW_INSET: f32 = 10.;
            const LABEL_W: f32 = 76.;
            let mut labels = row().pl(ROW_INSET).gap(12.).child(el().w(LABEL_W));
            for i in &order {
                labels = labels.child(el().grow(1.).min_w(0.).child(tag(t, *i)))
            }
            diff = diff.child(labels);
            // Copy and Use for each column's prompt, matching the detail view. The bar sits
            // directly above the Prompt row, which take_params always lists first.
            let prompt_cells: Vec<&str> = values
                .iter()
                .map(|rows| {
                    rows.iter()
                        .find(|(k, _)| k == "Prompt")
                        .map(|(_, val)| val.as_str())
                        .unwrap_or("")
                })
                .collect();
            let has_prompt = values.iter().any(|v| v.iter().any(|(k, _)| k == "Prompt"));
            let prompts_same = prompt_cells.iter().all(|c| *c == prompt_cells[0]);
            if has_prompt && !(v.diff_only && prompts_same) {
                let compact = order.len() > 2;
                let mut bar = row()
                    .key("compare-prompt-actions")
                    .pl(ROW_INSET)
                    .gap(12.)
                    .center_y()
                    .child(el().w(LABEL_W));
                for i in &order {
                    let r = takes[*i];
                    let copied = comfy_core::workflows::prompt_text(&r.prompt);
                    let empty = copied.is_empty();
                    let id = r.id.clone();
                    let letter = letter(*i);
                    let mut copy_btn =
                        ui::button("Copy", Ghost, Sm, empty, t, |_: &mut StudioApp| {})
                            .key(format!("compare-copy-{letter}"))
                            .on_press_tx(move |s: &mut StudioApp, tx| {
                                tx.copy(copied.clone());
                                s.push_toast(
                                    crate::state::NoticeTone::Success,
                                    "Copied the prompt.",
                                    None,
                                );
                            });
                    let mut use_btn =
                        ui::button("Use", Ghost, Sm, empty, t, move |s: &mut StudioApp| {
                            s.reuse_result_prompt(&id)
                        })
                        .help("Put this prompt in the prompt bar".to_string())
                        .key(format!("compare-use-{letter}"));
                    if compact {
                        copy_btn = copy_btn.px(6.);
                        use_btn = use_btn.px(6.);
                    }
                    let mut col_bar = row().grow(1.).min_w(0.).gap(2.).center_y();
                    if compact {
                        col_bar = col_bar.flex_wrap();
                    }
                    bar = bar.child(col_bar.child(copy_btn).child(use_btn))
                }
                diff = diff.child(bar);
            }
            for key in keys {
                let cells: Vec<_> = values
                    .iter()
                    .map(|rows| {
                        rows.iter()
                            .find(|(k, _)| *k == key)
                            .map(|(_, v)| v.as_str())
                            .unwrap_or("")
                    })
                    .collect();
                let same = cells.iter().all(|v| *v == cells[0]);
                if same && v.diff_only {
                    continue;
                }
                let mut r = row().gap(12.).w_full().pl(ROW_INSET).items_start().child(
                    text(key.clone())
                        .w(LABEL_W)
                        .font(Type::SMALL)
                        .color(if same { t.p.faint } else { t.p.ink }),
                );
                if !same {
                    r = r
                        .key(format!("compare-diff-row-{key}"))
                        .border_sides([0., 0., 0., 2.], t.p.accent_text)
                } else {
                    r = r.key(format!("compare-same-row-{key}"))
                }
                for (i, val) in cells.iter().enumerate() {
                    if same && i > 0 {
                        break;
                    }
                    if matches!(key.as_str(), "Prompt" | "Avoid") {
                        let baseline = if i == 0 { 1 } else { 0 };
                        let tokens = comfy_core::capabilities::diff_tokens(val, cells[baseline]).0;
                        let mut words = row().w_full().flex_wrap().gap(2.);
                        for token in tokens {
                            let mut word = text(token.text)
                                .wrap()
                                .shrink()
                                .font(Type::SMALL)
                                .color(if token.changed { t.p.ink } else { t.p.muted });
                            if token.changed {
                                word = word.fill(t.p.accent_bg).radius(4.)
                            }
                            words = words.child(word)
                        }
                        r = r.child(col().grow(1.).min_w(0.).gap(4.).child(words))
                    } else {
                        // A shared value is one cell that spans every column; a differing
                        // value truncates inside its own column.
                        r = r.child(
                            el().min_w(0.).grow(1.).child(
                                text(val.to_string())
                                    .w_full()
                                    .font(
                                        if val.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                                            Type::NUM_LG
                                        } else {
                                            Type::SMALL
                                        },
                                    )
                                    .wrap()
                                    .color(if same { t.p.muted } else { t.p.ink }),
                            ),
                        )
                    }
                }
                diff = diff.child(r)
            }
            diff
        },
    );
    let narrow = rune::memo::layout_with("topbar", |r| r[2] < 1280.).unwrap_or(false);
    let clip_ids: Vec<_> = takes
        .iter()
        .filter(|r| r.animated)
        .map(|r| r.id.clone())
        .collect();
    let pane = if clip_ids.is_empty() {
        pane
    } else {
        col()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .child(pane)
            .child(s.transport(clip_ids, t))
    };
    let body = if narrow {
        col()
            .grow(1.)
            .min_h(0.)
            .child(pane)
            .child(diff.w_full().h(220.))
    } else {
        row()
            .grow(1.)
            .min_h(0.)
            .child(pane)
            .child(diff.w(340.).h_full())
    };
    Some(
        col()
            .key("compare-view")
            .role("dialog")
            .label("Compare takes")
            .on_key(|s: &mut StudioApp, ev, _| {
                let n = s.tray().len();
                s.compare_view.as_mut().is_some_and(|v| v.press(&ev.key, n))
            })
            .on_key_up(|s: &mut StudioApp, ev, _| {
                if matches!(&ev.key,rune::Key::Text(k) if k==" ")
                    && let Some(v) = &mut s.compare_view
                    && v.space_held
                {
                    v.space_held = false;
                    return true;
                }
                false
            })
            .modal_tx(false, |s: &mut StudioApp, _| close(s))
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(t.p.canvas)
            .on_press(|_: &mut StudioApp| {})
            .child(header)
            .child(body.padding(24.)),
    )
}
