use crate::pixel_icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use comfy_core::workflows::{as_link, graph_layout};
use rune::{
    Color, Cursor, El, LineCap, MagnifyEvent, Path, Phase, Shape, WheelEvent, canvas, col, el,
    row, scene_clock, spacer, text,
};
use rune_kit::TextInput;
use serde_json::Value;
use std::collections::HashMap;

fn px_hud_button(label: &str, primary: bool, danger: bool, t: &StudioTheme) -> El {
    let (bg, fg, hover_bg) = if danger {
        (t.p.danger_bg, t.p.danger, t.p.danger_bg)
    } else if primary {
        (t.p.coral, t.p.on_coral, t.p.coral)
    } else {
        (t.p.card, t.p.ink, t.p.sea_bg)
    };
    let inner = row()
        .center_y()
        .px(10.0)
        .py(4.0)
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .fill(bg)
        .hover(hover_bg)
        .child(text(label.to_string()).font(Type::PX).color(fg));
    if primary || danger {
        t.framed(inner)
    } else {
        t.outlined(inner)
    }
}

fn pixel_bypass_switch(
    active: bool,
    t: &StudioTheme,
    on_toggle: impl Fn(&mut StudioApp) + 'static,
) -> El {
    row()
        .size(30.0, 16.0)
        .padding(2.0)
        .radius(4.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .fill(if active { t.p.coral } else { t.p.deep })
        .border(1.0, t.p.frame)
        .on_press(on_toggle)
        .child(if active { spacer() } else { el() })
        .child(
            el().size(10.0, 10.0)
                .radius(2.0)
                .fill(if active { t.p.on_coral } else { t.p.muted }),
        )
        .child(if active { el() } else { spacer() })
}

pub fn build_node_graph_mode(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let Some(wf) = s.active_workflow() else {
        return col()
            .key("node-graph-page")
            .w_full()
            .h_full()
            .fill(t.p.deep)
            .center()
            .child(
                text("Open or create a workflow to inspect its node graph.")
                    .font(Type::BODY)
                    .color(t.p.muted),
            );
    };

    let (base_positions, edges) = graph_layout(wf, &s.definitions);
    let query = s.graph_search.text.trim().to_ascii_lowercase();

    // Apply user drag offsets to each node's world position
    let mut pos_map: HashMap<String, (f32, f32, f32, f32)> = HashMap::new();
    for p in &base_positions {
        let off = s.node_offsets.get(&p.id).copied().unwrap_or([0.0, 0.0]);
        pos_map.insert(p.id.clone(), (p.x + off[0], p.y + off[1], p.width, p.height));
    }

    // Build GPU vector Shape for 3 px dot grid in `t.p.line` + typed cubic Bezier wires
    let mut wire_shape = Shape::new();
    let step = 36.0f32;
    let dot = 3.0f32;
    for gx in 0..67 {
        let x = gx as f32 * step;
        for gy in 0..50 {
            let y = gy as f32 * step;
            wire_shape = wire_shape.fill(
                [[x, y], [x + dot, y], [x + dot, y + dot], [x, y + dot]],
                t.p.line,
            );
        }
    }

    for edge in &edges {
        let Some(&(ox, oy, ow, _)) = pos_map.get(&edge.from_node) else {
            continue;
        };
        let Some(&(tx, ty, _, _)) = pos_map.get(&edge.to_node) else {
            continue;
        };
        let p0 = [ox + ow, oy + 46.0 + edge.from_slot as f32 * 22.0];
        let p3 = [tx, ty + 46.0 + edge.to_slot as f32 * 22.0];
        let dx = ((p3[0] - p0[0]).abs() * 0.5).clamp(48.0, 220.0);
        let p1 = [p0[0] + dx, p0[1]];
        let p2 = [p3[0] - dx, p3[1]];

        let bypassed =
            wf.bypassed.contains(&edge.from_node) || wf.bypassed.contains(&edge.to_node);
        let color = if bypassed {
            t.p.faint.alpha(0.35)
        } else {
            t.wire_color(&edge.data_type)
        };
        let path = Path::new().move_to(p0).cubic_to(p1, p2, p3);
        wire_shape = wire_shape.stroke_path(
            &path,
            if bypassed { 1.2 } else { 2.2 },
            LineCap::Round,
            color,
        );
    }

    let executing_node = match &s.run_phase {
        ActiveRunPhase::Running { node_id, .. } => node_id.as_deref(),
        _ => None,
    };

    let mut world = el()
        .key("graph-world")
        .size(2400.0, 1800.0)
        .live_offset(&s.graph_pan)
        .live_scale(&s.graph_zoom)
        .child(
            canvas(wire_shape)
                .key("graph-wires")
                .absolute(0.0, 0.0)
                .size(2400.0, 1800.0)
                .inert(),
        );

    for pos in &base_positions {
        let Some(&(nx, ny, nw, _)) = pos_map.get(&pos.id) else {
            continue;
        };
        let node = &wf.prompt[&pos.id];
        let title = node
            ._meta
            .as_ref()
            .and_then(|m| m.title.as_deref())
            .unwrap_or(&node.class_type);

        let matches_search = query.is_empty()
            || title.to_ascii_lowercase().contains(&query)
            || node.class_type.to_ascii_lowercase().contains(&query);
        let is_selected = s.selected_node_id.as_deref() == Some(pos.id.as_str());
        let is_executing = executing_node == Some(pos.id.as_str());
        let is_bypassed = wf.bypassed.contains(&pos.id);

        let border_color: Color = if is_executing || is_selected {
            t.p.coral
        } else if !query.is_empty() && matches_search {
            t.p.sea
        } else {
            t.p.frame
        };

        let nid_press = pos.id.clone();
        let nid_drag = pos.id.clone();
        let nid_bypass = pos.id.clone();

        // Header bar (`sea_bg` normally, `coral_bg` while executing; draggable)
        let header = row()
            .key(format!("node-hdr-{}", pos.id))
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(7.0)
            .center_y()
            .fill(if is_executing {
                t.p.coral_bg
            } else {
                t.p.sea_bg
            })
            .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
            .cursor(Cursor::Grab)
            .on_press(move |s: &mut StudioApp| {
                s.selected_node_id = Some(nid_press.clone());
            })
            .on_drag(move |s: &mut StudioApp, d, _| {
                s.selected_node_id = Some(nid_drag.clone());
                match d.phase {
                    Phase::Down => {
                        let cur = s.node_offsets.get(&nid_drag).copied().unwrap_or([0.0, 0.0]);
                        s.drag_start_offset = Some(cur);
                    }
                    _ => {
                        if let Some(start) = s.drag_start_offset {
                            let zoom = s.graph_zoom_val.max(0.25);
                            s.node_offsets.insert(
                                nid_drag.clone(),
                                [start[0] + d.dx / zoom, start[1] + d.dy / zoom],
                            );
                        }
                    }
                }
            })
            .child(el().size(7.0, 7.0).radius(1.0).fill(if is_executing {
                t.p.coral
            } else if is_bypassed {
                t.p.faint
            } else {
                t.p.sea
            }))
            .child(
                text(title.to_string())
                    .font(Type::LABEL)
                    .color(if is_bypassed { t.p.faint } else { t.p.ink }),
            )
            .child(spacer())
            .child(
                text(format!("#{}", pos.id))
                    .font(Type::PX)
                    .color(t.p.faint),
            );

        // Connected input & output socket rows
        let mut sockets_col = col().w_full().px(10.0).py(6.0).gap(4.0);
        let outputs = s
            .definitions
            .get(&node.class_type)
            .and_then(|d| d.output.clone())
            .unwrap_or_default();

        let linked_inputs: Vec<(&String, String)> = node
            .inputs
            .iter()
            .filter_map(|(k_in, v_in)| as_link(v_in, &wf.prompt).map(|(src, _)| (k_in, src)))
            .collect();

        let slot_rows = linked_inputs.len().max(outputs.len()).max(1);
        for slot in 0..slot_rows {
            let left_el = if let Some((inp_name, _)) = linked_inputs.get(slot) {
                row()
                    .center_y()
                    .gap(5.0)
                    .child(el().size(7.0, 7.0).radius(1.5).fill(t.p.muted))
                    .child(
                        text((*inp_name).clone())
                            .font(Type::SMALL)
                            .color(t.p.muted),
                    )
            } else {
                row()
            };

            let right_el = if let Some(out_type) = outputs.get(slot) {
                let c = t.wire_color(out_type);
                row()
                    .center_y()
                    .gap(5.0)
                    .child(text(out_type.clone()).font(Type::PX).color(t.p.muted))
                    .child(el().size(7.0, 7.0).radius(1.5).fill(c))
            } else {
                row()
            };

            sockets_col = sockets_col.child(
                row()
                    .w_full()
                    .h(18.0)
                    .center_y()
                    .child(left_el)
                    .child(spacer())
                    .child(right_el),
            );
        }

        // Inline widget values
        let mut widgets_col = col().w_full().px(10.0).pb(8.0).gap(4.0);
        for (inp_key, inp_val) in &node.inputs {
            if as_link(inp_val, &wf.prompt).is_some() {
                continue;
            }
            let display_val: String = match inp_val {
                Value::String(st) => st.chars().take(24).collect(),
                Value::Number(num) => num.to_string(),
                Value::Bool(b) => b.to_string(),
                other => other.to_string().chars().take(20).collect(),
            };
            widgets_col = widgets_col.child(
                row()
                    .w_full()
                    .h(22.0)
                    .px(7.0)
                    .radius(4.0)
                    .fill(t.p.deep)
                    .border(1.0, t.p.line)
                    .center_y()
                    .child(text(inp_key.clone()).font(Type::SMALL).color(t.p.faint))
                    .child(spacer())
                    .child(text(display_val).font(Type::PX).color(t.p.ink)),
            );
        }

        // Footer with pixel bypass switch
        let card_footer = row()
            .w_full()
            .px(10.0)
            .pb(8.0)
            .center_y()
            .child(
                text(node.class_type.clone())
                    .font(Type::PX)
                    .color(t.p.faint),
            )
            .child(spacer())
            .child(pixel_bypass_switch(!is_bypassed, t, move |s: &mut StudioApp| {
                s.toggle_node_bypass(&nid_bypass);
            }));

        let mut card = col()
            .key(format!("graph-node-{}", pos.id))
            .absolute(nx, ny)
            .w(nw)
            .radius(6.0)
            .clip_rounded(6.0)
            .fill(t.p.card)
            .border(2.0, border_color)
            .box_shadow(t.hard_shadow())
            .child(header)
            .child(sockets_col)
            .child(widgets_col)
            .child(card_footer);

        if !query.is_empty() && !matches_search {
            card = card.layer_opacity(0.35);
        } else if is_bypassed {
            card = card.layer_opacity(0.58);
        }

        world = world.child(card);
    }

    // Floating canvas HUD bar
    let zoom_pct = (s.graph_zoom_val * 100.0).round() as i32;
    let is_running = matches!(s.run_phase, ActiveRunPhase::Running { .. });
    let hud_bar = row()
        .key("graph-hud")
        .w_full()
        .h(44.0)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(t.p.bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.p.line)
        .child(
            TextInput::new(&s.graph_search)
                .leading_icon(&pixel_icons::SEARCH)
                .placeholder("Search nodes by title or class...")
                .width(Some(240.0))
                .on_edit(|s: &mut StudioApp| &mut s.graph_search)
                .build(k)
                .key("graph-search-input"),
        )
        .child(
            t.outlined(
                el().px(8.0)
                    .py(3.0)
                    .radius(4.0)
                    .fill(t.p.card)
                    .child(
                        text(format!(
                            "{} NODES · {} LINKS",
                            base_positions.len(),
                            edges.len()
                        ))
                        .font(Type::PX)
                        .color(t.p.muted),
                    ),
            ),
        )
        .child(spacer())
        .child(
            px_hud_button("-", false, false, t).on_press(|s: &mut StudioApp| {
                s.graph_zoom_val = (s.graph_zoom_val - 0.15).clamp(0.35, 2.2);
                s.graph_zoom.set(s.graph_zoom_val);
            }),
        )
        .child(
            text(format!("{zoom_pct}%"))
                .font(Type::PX)
                .color(t.p.muted),
        )
        .child(
            px_hud_button("+", false, false, t).on_press(|s: &mut StudioApp| {
                s.graph_zoom_val = (s.graph_zoom_val + 0.15).clamp(0.35, 2.2);
                s.graph_zoom.set(s.graph_zoom_val);
            }),
        )
        .child(
            px_hud_button("RESET", false, false, t)
                .on_press(|s: &mut StudioApp| {
                    s.graph_pan_val = [24.0, 24.0];
                    s.graph_zoom_val = 1.0;
                    s.graph_pan.set(s.graph_pan_val);
                    s.graph_zoom.set(1.0);
                    s.node_offsets.clear();
                })
                .key("graph-reset-view"),
        )
        .child(
            px_hud_button(
                if is_running { "STOP" } else { "GENERATE" },
                !is_running,
                is_running,
                t,
            )
            .on_press(|s: &mut StudioApp| {
                if matches!(s.run_phase, ActiveRunPhase::Running { .. }) {
                    s.stop_runs();
                } else {
                    s.generate(scene_clock().now);
                }
            })
            .key("graph-queue-btn"),
        );

    let viewport = el()
        .key("graph-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.p.deep)
        .clip_rounded(0.0)
        .on_wheel(|s: &mut StudioApp, e: WheelEvent, tx| {
            if e.mods.cmd || e.mods.ctrl {
                let factor = (1.0 - e.dy / 240.0).clamp(0.8, 1.25);
                s.graph_zoom_val = (s.graph_zoom_val * factor).clamp(0.35, 2.2);
                s.graph_zoom.set(s.graph_zoom_val);
            } else {
                s.graph_pan_val[0] = (s.graph_pan_val[0] + e.dx).clamp(-1600.0, 640.0);
                s.graph_pan_val[1] = (s.graph_pan_val[1] + e.dy).clamp(-1200.0, 480.0);
                s.graph_pan.set(s.graph_pan_val);
            }
            tx.live_only();
            true
        })
        .on_magnify(|s: &mut StudioApp, e: MagnifyEvent, tx| {
            s.graph_zoom_val = (s.graph_zoom_val * (1.0 + e.delta)).clamp(0.35, 2.2);
            s.graph_zoom.set(s.graph_zoom_val);
            tx.live_only();
            true
        })
        .child(world);

    col()
        .key("node-graph-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(hud_bar)
        .child(viewport)
}
