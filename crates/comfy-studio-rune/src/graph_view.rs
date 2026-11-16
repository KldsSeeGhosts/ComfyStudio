use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::StudioTheme;
use comfy_core::workflows::{as_link, graph_layout};
use rune::{
    Cursor, El, LineCap, MagnifyEvent, Path, Phase, Shape, WheelEvent, canvas, col, el, row,
    scene_clock, spacer, text,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, Switch, TextInput,
};
use serde_json::Value;
use std::collections::HashMap;

pub fn build_node_graph_mode(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let Some(wf) = s.active_workflow() else {
        return col().w_full().h_full().center().child(
            text("Open or create a workflow to inspect its node graph.")
                .font(k.ty.body)
                .color(k.c.text_muted),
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

    // Build GPU vector Shape for background grid + typed cubic Bezier wires
    let mut wire_shape = Shape::new();
    let step = 48.0f32;
    for gx in 0..48 {
        let x = gx as f32 * step;
        wire_shape = wire_shape.line([x, 0.0], [x, 1800.0], 0.5, LineCap::Butt, t.canvas_grid);
    }
    for gy in 0..38 {
        let y = gy as f32 * step;
        wire_shape = wire_shape.line([0.0, y], [2400.0, y], 0.5, LineCap::Butt, t.canvas_grid);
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
            k.c.text_faint.alpha(0.35)
        } else {
            t.wire_color(&edge.data_type)
        };
        let path = Path::new()
            .move_to(p0)
            .cubic_to(p1, p2, p3);
        wire_shape = wire_shape.stroke_path(
            &path,
            if bypassed { 1.2 } else { 2.1 },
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

        let border_color = if is_executing {
            t.live
        } else if is_selected {
            k.c.text_base
        } else if !query.is_empty() && matches_search {
            t.ok
        } else {
            k.c.border_base
        };

        let nid_press = pos.id.clone();
        let nid_drag = pos.id.clone();
        let nid_bypass = pos.id.clone();

        // Header bar (draggable to reposition node in world space)
        let header = row()
            .key(format!("node-hdr-{}", pos.id))
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .fill(if is_executing {
                t.live_wash
            } else {
                t.node_header
            })
            .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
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
            .child(
                el().size(7.0, 7.0)
                    .radius(3.5)
                    .fill(if is_executing {
                        t.live
                    } else if is_bypassed {
                        k.c.text_faint
                    } else {
                        t.ok
                    }),
            )
            .child(
                text(title.to_string())
                    .font(k.ty.small_medium)
                    .color(if is_bypassed {
                        k.c.text_faint
                    } else {
                        k.c.text_base
                    }),
            )
            .child(spacer())
            .child(
                text(format!("#{}", pos.id))
                    .font(k.ty.small)
                    .color(k.c.text_faint),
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
            .filter_map(|(k_in, v_in)| {
                as_link(v_in, &wf.prompt).map(|(src, _)| (k_in, src))
            })
            .collect();

        let slot_rows = linked_inputs.len().max(outputs.len()).max(1);
        for slot in 0..slot_rows {
            let left_el = if let Some((inp_name, _)) = linked_inputs.get(slot) {
                row()
                    .center_y()
                    .gap(5.0)
                    .child(el().size(7.0, 7.0).radius(3.5).fill(k.c.text_muted))
                    .child(text((*inp_name).clone()).font(k.ty.small).color(k.c.text_muted))
            } else {
                row()
            };

            let right_el = if let Some(out_type) = outputs.get(slot) {
                let c = t.wire_color(out_type);
                row()
                    .center_y()
                    .gap(5.0)
                    .child(text(out_type.clone()).font(k.ty.small).color(k.c.text_muted))
                    .child(el().size(7.0, 7.0).radius(3.5).fill(c))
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

        // Inline widget values (Nodes 2.0 style card pills)
        let mut widgets_col = col().w_full().px(10.0).pb(8.0).gap(4.0);
        for (inp_key, inp_val) in &node.inputs {
            if as_link(inp_val, &wf.prompt).is_some() {
                continue;
            }
            let display_val: String = match inp_val {
                Value::String(st) => st.chars().take(26).collect(),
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
                    .fill(k.c.layer_02)
                    .center_y()
                    .child(text(inp_key.clone()).font(k.ty.small).color(k.c.text_faint))
                    .child(spacer())
                    .child(text(display_val).font(k.ty.small_medium).color(k.c.text_base)),
            );
        }

        // Footer with bypass toggle
        let card_footer = row()
            .w_full()
            .px(10.0)
            .pb(8.0)
            .center_y()
            .child(
                text(node.class_type.clone())
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            )
            .child(spacer())
            .child(
                Switch::new(!is_bypassed)
                    .on_toggle(move |s: &mut StudioApp| s.toggle_node_bypass(&nid_bypass))
                    .build(k),
            );

        let mut card = col()
            .key(format!("graph-node-{}", pos.id))
            .absolute(nx, ny)
            .w(nw)
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(t.node_bg)
            .border(if is_selected || is_executing { 1.5 } else { 1.0 }, border_color)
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

    // Floating canvas toolbar (Comfy Desktop Nodes 2.0 controls: search, zoom, fit, queue run)
    let zoom_pct = (s.graph_zoom_val * 100.0).round() as i32;
    let hud_bar = row()
        .key("graph-hud")
        .w_full()
        .h(42.0)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_weak)
        .child(
            TextInput::new(&s.graph_search)
                .leading_icon(&icons::SEARCH)
                .placeholder("Search nodes by title or class…")
                .width(Some(240.0))
                .on_edit(|s: &mut StudioApp| &mut s.graph_search)
                .build(k)
                .key("graph-search-input"),
        )
        .child(
            Badge::new(format!("{} nodes · {} links", base_positions.len(), edges.len()))
                .variant(BadgeVariant::Neutral)
                .build(k),
        )
        .child(spacer())
        .child(
            Button::new("−")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut StudioApp| {
                    s.graph_zoom_val = (s.graph_zoom_val - 0.15).clamp(0.35, 2.2);
                    s.graph_zoom.set(s.graph_zoom_val);
                })
                .build(k),
        )
        .child(
            text(format!("{zoom_pct}%"))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        )
        .child(
            Button::new("+")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut StudioApp| {
                    s.graph_zoom_val = (s.graph_zoom_val + 0.15).clamp(0.35, 2.2);
                    s.graph_zoom.set(s.graph_zoom_val);
                })
                .build(k),
        )
        .child(
            Button::new("Reset view")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut StudioApp| {
                    s.graph_pan_val = [24.0, 24.0];
                    s.graph_zoom_val = 1.0;
                    s.graph_pan.set(s.graph_pan_val);
                    s.graph_zoom.set(1.0);
                    s.node_offsets.clear();
                })
                .build(k)
                .key("graph-reset-view"),
        )
        .child(
            Button::new(if matches!(s.run_phase, ActiveRunPhase::Running { .. }) {
                "Stop"
            } else {
                "Queue Prompt ⌘↵"
            })
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut StudioApp| {
                if matches!(s.run_phase, ActiveRunPhase::Running { .. }) {
                    s.stop_runs();
                } else {
                    s.generate(scene_clock().now);
                }
            })
            .build(k)
            .key("graph-queue-btn"),
        );

    let viewport = el()
        .key("graph-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.canvas_bg)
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
