use crate::saved_state::{canonical_json, is_saved_state_signature, saved_state_signature};
use crate::server_files::RECIPE_DIR;
use crate::types::{
    Asset, Control, ControlGroup, ControlKind, Dimensions, GenerationResult, MediaKind,
    NodeDefinition, NodeDefinitions, OutputMode, Prompt, PromptMeta, PromptNode, SeedMode,
    Workflow, WorkflowSource,
};
use rand::Rng;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use uuid::Uuid;

const UI_ONLY: [&str; 4] = ["Note", "MarkdownNote", "Reroute", "PrimitiveNode"];
const SEED_MODES: [&str; 4] = ["randomize", "fixed", "increment", "decrement"];

pub fn humanize(value: &str) -> String {
    match value {
        "ckpt_name" | "unet_name" => return "Model".into(),
        "sampler_name" => return "Sampler".into(),
        "scheduler" => return "Scheduler".into(),
        "cfg" => return "CFG scale".into(),
        "denoise" => return "Denoise".into(),
        "lora_name" => return "LoRA".into(),
        "clip_name" => return "Text encoder".into(),
        "vae_name" => return "VAE".into(),
        "noise_seed" => return "Seed".into(),
        "batch_size" => return "Batch size".into(),
        "strength_model" => return "LoRA strength".into(),
        _ => {}
    }
    let words: Vec<String> = value
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            if matches!(lower.as_str(), "cfg" | "vae" | "clip" | "lora") {
                lower.to_ascii_uppercase()
            } else {
                w.to_string()
            }
        })
        .collect();
    let joined = words.join(" ");
    let mut chars = joined.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => value.to_string(),
    }
}

pub fn as_link(value: &Value, prompt: &Prompt) -> Option<(String, usize)> {
    let arr = value.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let id = arr[0].as_str()?;
    let slot = arr[1].as_u64()? as usize;
    prompt.contains_key(id).then(|| (id.to_string(), slot))
}

pub fn validate_prompt(value: &Value) -> Result<Prompt, String> {
    canonical_json(value)?;
    let map = value
        .as_object()
        .ok_or_else(|| "The workflow must be a JSON object.".to_string())?;
    if map.is_empty() {
        return Err("This is not a ComfyUI API workflow. Export \"API format\" from ComfyUI, or import an editor workflow.".into());
    }
    let mut out = Prompt::new();
    for (id, raw_node) in map {
        let obj = raw_node.as_object().ok_or_else(|| {
            "This is not a ComfyUI API workflow. Export \"API format\" from ComfyUI, or import an editor workflow.".to_string()
        })?;
        let class_type = obj
            .get("class_type")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Every node in an API workflow must have a class_type.".to_string())?
            .to_string();
        let inputs_obj = obj
            .get("inputs")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                "Every node in an API workflow must have an inputs object.".to_string()
            })?;
        let inputs: BTreeMap<String, Value> = inputs_obj
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let _meta = match obj.get("_meta") {
            None | Some(Value::Null) => None,
            Some(Value::Object(meta)) => {
                let title = match meta.get("title") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(_) => return Err("Node _meta.title must be a string.".into()),
                };
                Some(PromptMeta { title })
            }
            Some(_) => return Err("Node _meta must be an object.".into()),
        };
        out.insert(
            id.clone(),
            PromptNode {
                class_type,
                inputs,
                _meta,
            },
        );
    }
    Ok(out)
}

#[derive(Clone, Debug)]
struct DeclaredInput<'a> {
    kind: &'a Value,
    options: &'a Value,
}

fn declared_inputs(def: Option<&NodeDefinition>) -> Vec<(String, DeclaredInput<'_>)> {
    let Some(def) = def else {
        return Vec::new();
    };
    let mut combined = BTreeMap::new();
    for (k, v) in &def.input.required {
        combined.insert(k, v);
    }
    for (k, v) in &def.input.optional {
        combined.entry(k).or_insert(v);
    }
    let mut ordered = Vec::with_capacity(combined.len());
    if let Some(order) = &def.input_order {
        for key in order.required.iter().chain(order.optional.iter()) {
            if let Some(pair) = combined.remove_entry(key) {
                ordered.push(pair);
            }
        }
    }
    ordered.extend(combined);
    ordered
        .into_iter()
        .filter_map(|(key, spec)| {
            let arr = spec.as_array()?;
            let raw_type = arr.first()?;
            let opts = arr.get(1).unwrap_or(&Value::Null);
            let kind = if raw_type.as_str() == Some("COMBO") {
                opts.get("options").unwrap_or(raw_type)
            } else {
                raw_type
            };
            Some((
                key.clone(),
                DeclaredInput {
                    kind,
                    options: opts,
                },
            ))
        })
        .collect()
}

fn widget_keys_for_ui_node(
    node: &serde_json::Map<String, Value>,
    definitions: &NodeDefinitions,
) -> Vec<String> {
    let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
    if let Some(inputs) = node.get("inputs").and_then(Value::as_array) {
        let widget_inputs: Vec<String> = inputs
            .iter()
            .filter_map(Value::as_object)
            .filter(|inp| inp.get("widget").is_some_and(|w| !w.is_null()))
            .filter_map(|inp| {
                inp.get("widget")
                    .and_then(Value::as_object)
                    .and_then(|w| w.get("name"))
                    .and_then(Value::as_str)
                    .or_else(|| inp.get("name").and_then(Value::as_str))
                    .map(ToOwned::to_owned)
            })
            .collect();
        if !widget_inputs.is_empty() {
            return widget_inputs;
        }
    }
    declared_inputs(definitions.get(node_type))
        .into_iter()
        .filter(|(_, decl)| {
            let force_input = decl
                .options
                .get("forceInput")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let widgetable = decl.kind.is_array()
                || matches!(
                    decl.kind.as_str(),
                    Some("INT" | "FLOAT" | "STRING" | "BOOLEAN")
                );
            !force_input && widgetable
        })
        .map(|(k, _)| k)
        .collect()
}

fn id_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => n.as_i64().filter(|i| *i >= 0).map(|i| i.to_string()),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct ParsedLink {
    id: String,
    origin_id: String,
    origin_slot: usize,
    target_id: String,
}

fn parse_ui_link(raw: &Value) -> Option<ParsedLink> {
    if let Some(arr) = raw.as_array() {
        if arr.len() < 5 {
            return None;
        }
        Some(ParsedLink {
            id: id_str(&arr[0])?,
            origin_id: id_str(&arr[1])?,
            origin_slot: arr[2].as_u64()? as usize,
            target_id: id_str(&arr[3])?,
        })
    } else if let Some(obj) = raw.as_object() {
        Some(ParsedLink {
            id: id_str(obj.get("id")?)?,
            origin_id: id_str(obj.get("origin_id")?)?,
            origin_slot: obj.get("origin_slot")?.as_u64()? as usize,
            target_id: id_str(obj.get("target_id")?)?,
        })
    } else {
        None
    }
}

fn is_uuid_subgraph(node_type: &str) -> bool {
    node_type.len() == 36
        && node_type.as_bytes().get(8) == Some(&b'-')
        && node_type.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub fn ui_to_prompt(
    graph: &Value,
    definitions: &NodeDefinitions,
) -> Result<(Prompt, Vec<String>), String> {
    let root = graph
        .as_object()
        .ok_or("Editor workflow must be an object.")?;
    let raw_nodes = root
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("Editor workflow has no nodes array.")?;
    let raw_links = root
        .get("links")
        .and_then(Value::as_array)
        .ok_or("Editor workflow has no link table.")?;

    let mut issues: Vec<String> = Vec::new();
    let mut nodes_by_id: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for raw in raw_nodes {
        let obj = raw
            .as_object()
            .ok_or("Malformed node in editor workflow.")?;
        let id = id_str(obj.get("id").ok_or("Node missing id.")?)
            .ok_or("Invalid node id in editor workflow.")?;
        let node_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        if node_type.is_empty() {
            return Err("Editor workflow contains a node with an empty type.".into());
        }
        nodes_by_id.insert(id, obj);
    }
    if nodes_by_id.len() != raw_nodes.len() {
        issues.push("This workflow has duplicate node ids. Export API format instead.".into());
    }

    let mut links_by_id: HashMap<String, ParsedLink> = HashMap::new();
    for raw in raw_links {
        let parsed = parse_ui_link(raw).ok_or("Malformed link in editor workflow.")?;
        links_by_id.insert(parsed.id.clone(), parsed);
    }
    if links_by_id.len() != raw_links.len() {
        issues.push("This workflow has duplicate link ids. Export API format instead.".into());
    }

    let resolve_link = |initial: &str, issues: &mut Vec<String>| -> Option<Value> {
        let mut current = initial.to_string();
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(current.clone()) {
                return None;
            }
            let link = links_by_id.get(&current)?;
            let source = nodes_by_id.get(&link.origin_id)?;
            let mode = source.get("mode").and_then(Value::as_i64).unwrap_or(0);
            if mode == 2 {
                return None;
            }
            let stype = source.get("type").and_then(Value::as_str).unwrap_or("");
            if stype == "PrimitiveNode" {
                return source
                    .get("widgets_values")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .cloned();
            }
            if stype == "Reroute" {
                let upstream = source
                    .get("inputs")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter()
                            .filter_map(Value::as_object)
                            .find_map(|inp| inp.get("link").and_then(id_str))
                    })?;
                current = upstream;
                continue;
            }
            if mode == 4 {
                let title = source.get("title").and_then(Value::as_str).unwrap_or(stype);
                issues.push(format!(
                    "{title} #{}: bypassed nodes need API-format export.",
                    link.origin_id
                ));
                return None;
            }
            return Some(json!([link.origin_id, link.origin_slot]));
        }
    };

    let mut prompt = Prompt::new();
    for raw in raw_nodes {
        let Some(node) = raw.as_object() else {
            continue;
        };
        let Some(id) = node.get("id").and_then(id_str) else {
            continue;
        };
        let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
        let mode = node.get("mode").and_then(Value::as_i64).unwrap_or(0);
        if UI_ONLY.contains(&node_type) || mode == 2 {
            continue;
        }
        if mode == 4 {
            let title = node
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(node_type);
            issues.push(format!(
                "{title} #{id}: bypassed nodes need API-format export."
            ));
            continue;
        }
        if is_uuid_subgraph(node_type) {
            let title = node
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Subgraph");
            issues.push(format!(
                "{title} #{id}: export API format to flatten this subgraph safely."
            ));
            continue;
        }
        let mut inputs = BTreeMap::new();
        let widgets = widget_keys_for_ui_node(node, definitions);
        match node.get("widgets_values") {
            Some(Value::Array(values)) => {
                let mut cursor = 0usize;
                for key in &widgets {
                    if key == "upload" {
                        if cursor < values.len() {
                            cursor += 1;
                        }
                        continue;
                    }
                    if cursor >= values.len() {
                        issues.push(format!("{node_type} #{id}: no saved value for {key}."));
                        continue;
                    }
                    inputs.insert(key.clone(), values[cursor].clone());
                    cursor += 1;
                    if key.to_ascii_lowercase().contains("seed")
                        && values
                            .get(cursor)
                            .and_then(Value::as_str)
                            .is_some_and(|m| SEED_MODES.contains(&m))
                    {
                        cursor += 1;
                    }
                }
                if cursor < values.len() && widgets.is_empty() {
                    issues.push(format!(
                        "{node_type} #{id}: connect to the server to map its {} saved widget values.",
                        values.len()
                    ));
                } else if cursor < values.len() {
                    issues.push(format!(
                        "{node_type} #{id}: widget ordering is ambiguous. Export API format rather than guessing."
                    ));
                }
            }
            Some(Value::Object(map)) => {
                for (k, v) in map {
                    inputs.insert(k.clone(), v.clone());
                }
            }
            _ => {}
        }

        if let Some(node_inputs) = node.get("inputs").and_then(Value::as_array) {
            for inp in node_inputs.iter().filter_map(Value::as_object) {
                let Some(inp_name) = inp.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(link_id) = inp.get("link").and_then(id_str) {
                    if let Some(link) = links_by_id.get(&link_id) {
                        if link.target_id != id {
                            issues.push(format!(
                                "{node_type} #{id}: {inp_name} has a mismatched link target."
                            ));
                            continue;
                        }
                    }
                    if let Some(resolved) = resolve_link(&link_id, &mut issues) {
                        inputs.insert(inp_name.to_string(), resolved);
                    } else {
                        issues.push(format!("{node_type} #{id}: could not resolve {inp_name}."));
                    }
                }
            }
        }

        if let Some(def) = definitions.get(node_type) {
            for req in def.input.required.keys() {
                if !inputs.contains_key(req) {
                    issues.push(format!(
                        "{node_type} #{id}: required input {req} needs API-format export."
                    ));
                }
            }
        }

        let title = node
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(node_type)
            .to_string();
        prompt.insert(
            id,
            PromptNode {
                class_type: node_type.to_string(),
                inputs,
                _meta: Some(PromptMeta { title: Some(title) }),
            },
        );
    }

    let mut deduped = Vec::new();
    for item in issues {
        if !deduped.contains(&item) {
            deduped.push(item);
        }
    }
    Ok((prompt, deduped))
}

fn valid_id_value(v: &Value) -> bool {
    match v {
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_i64().is_some_and(|i| i >= 0) || n.as_u64().is_some(),
        _ => false,
    }
}

fn valid_slot_value(v: &Value) -> bool {
    v.as_i64().is_some_and(|i| i >= 0)
}

/// Structural check for a ComfyUI editor (UI) workflow: a `nodes` array and a `links`
/// table in either the array or object serialization litegraph produces.
fn is_editor_graph(value: &Value) -> bool {
    let Some(root) = value.as_object() else {
        return false;
    };
    let (Some(nodes), Some(links)) = (
        root.get("nodes").and_then(Value::as_array),
        root.get("links").and_then(Value::as_array),
    ) else {
        return false;
    };
    let valid_node = |node: &Value| -> bool {
        let Some(obj) = node.as_object() else {
            return false;
        };
        if !obj.get("id").is_some_and(valid_id_value) {
            return false;
        }
        if !obj
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty())
        {
            return false;
        }
        match obj.get("title") {
            None | Some(Value::Null) | Some(Value::String(_)) => {}
            Some(_) => return false,
        }
        match obj.get("inputs") {
            None | Some(Value::Null) => {}
            Some(Value::Array(inputs)) => {
                let valid_input = |inp: &Value| -> bool {
                    let Some(io) = inp.as_object() else {
                        return false;
                    };
                    if !io.get("name").is_some_and(|n| n.is_string()) {
                        return false;
                    }
                    match io.get("link") {
                        None | Some(Value::Null) => {}
                        Some(link) if valid_id_value(link) => {}
                        Some(_) => return false,
                    }
                    match io.get("widget") {
                        None | Some(Value::Null) => {}
                        Some(Value::Object(w)) => match w.get("name") {
                            None | Some(Value::Null) | Some(Value::String(_)) => {}
                            Some(_) => return false,
                        },
                        Some(_) => return false,
                    }
                    true
                };
                if !inputs.iter().all(valid_input) {
                    return false;
                }
            }
            Some(_) => return false,
        }
        match obj.get("widgets_values") {
            None | Some(Value::Null) | Some(Value::Array(_)) | Some(Value::Object(_)) => true,
            Some(_) => false,
        }
    };
    let valid_link = |link: &Value| -> bool {
        if let Some(arr) = link.as_array() {
            arr.len() >= 6
                && valid_id_value(&arr[0])
                && valid_id_value(&arr[1])
                && valid_slot_value(&arr[2])
                && valid_id_value(&arr[3])
                && valid_slot_value(&arr[4])
        } else if let Some(obj) = link.as_object() {
            obj.get("id").is_some_and(valid_id_value)
                && obj.get("origin_id").is_some_and(valid_id_value)
                && obj.get("origin_slot").is_some_and(valid_slot_value)
                && obj.get("target_id").is_some_and(valid_id_value)
                && obj.get("target_slot").is_some_and(valid_slot_value)
        } else {
            false
        }
    };
    nodes.iter().all(valid_node) && links.iter().all(valid_link)
}

/// A numeric counter for litegraph ids: numbers pass through, numeric strings parse,
/// anything else counts as 0 (mirrors `counter` in `src/workflows.ts`).
fn counter(value: &Value) -> i64 {
    match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .unwrap_or(0),
        Value::String(s) if !s.is_empty() => s.parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}

/// Reads a `[x, y]` pair from a JSON value, falling back when absent or malformed.
fn point_pair(value: Option<&Value>, fallback: [f64; 2]) -> [f64; 2] {
    let Some(arr) = value.and_then(Value::as_array) else {
        return fallback;
    };
    match (
        arr.first().and_then(Value::as_f64),
        arr.get(1).and_then(Value::as_f64),
    ) {
        (Some(x), Some(y)) => [x, y],
        _ => fallback,
    }
}

/// `(id, origin_id, origin_slot, target_id, target_slot)` for either link serialization.
fn link_parts(raw: &Value) -> Option<(String, String, usize, String, usize)> {
    if let Some(arr) = raw.as_array() {
        if arr.len() < 5 {
            return None;
        }
        Some((
            id_str(&arr[0])?,
            id_str(&arr[1])?,
            arr[2].as_u64()? as usize,
            id_str(&arr[3])?,
            arr.get(4).and_then(Value::as_u64).unwrap_or(0) as usize,
        ))
    } else if let Some(obj) = raw.as_object() {
        Some((
            id_str(obj.get("id")?)?,
            id_str(obj.get("origin_id")?)?,
            obj.get("origin_slot")?.as_u64()? as usize,
            id_str(obj.get("target_id")?)?,
            obj.get("target_slot").and_then(Value::as_u64).unwrap_or(0) as usize,
        ))
    } else {
        None
    }
}

fn socket_type_name(kind: &Value) -> String {
    match kind {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(","),
        _ => "*".to_string(),
    }
}

/// Mirrors LoRA loaders added or removed in `prompt` into the editor `graph`: new nodes
/// with their links, removed nodes with theirs, and consumers rewired. Any other
/// structural difference is left alone, so the round-trip check in `patch_editor_graph`
/// fails and the workflow stays recipe-only.
fn mirror_lora_structure(
    graph: &mut serde_json::Map<String, Value>,
    prompt: &Prompt,
    definitions: &NodeDefinitions,
) {
    let Some(nodes_arr) = graph.get("nodes").and_then(Value::as_array) else {
        return;
    };
    let present: HashSet<String> = nodes_arr
        .iter()
        .filter_map(|n| n.get("id").and_then(id_str))
        .collect();
    let added: HashSet<String> = prompt
        .keys()
        .filter(|id| !present.contains(*id) && is_lora_class(&prompt[*id].class_type, definitions))
        .cloned()
        .collect();
    let removed: HashSet<String> = nodes_arr
        .iter()
        .filter_map(Value::as_object)
        .filter(|node| {
            let mode = node.get("mode").and_then(Value::as_i64).unwrap_or(0);
            let id = node.get("id").and_then(id_str).unwrap_or_default();
            let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
            mode == 0
                && !id.is_empty()
                && !prompt.contains_key(&id)
                && is_lora_class(node_type, definitions)
        })
        .filter_map(|node| node.get("id").and_then(id_str))
        .collect();
    if added.is_empty() && removed.is_empty() {
        return;
    }

    let as_objects = graph
        .get("links")
        .and_then(Value::as_array)
        .and_then(|l| l.first())
        .is_some_and(Value::is_object);
    let mut next_link: i64 = [
        graph.get("last_link_id").map(counter).unwrap_or(0),
        graph
            .get("state")
            .and_then(Value::as_object)
            .and_then(|s| s.get("lastLinkId"))
            .map(counter)
            .unwrap_or(0),
    ]
    .into_iter()
    .chain(
        graph
            .get("links")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|l| link_parts(l).map(|p| counter(&json!(p.0))))
            .collect::<Vec<_>>(),
    )
    .max()
    .unwrap_or(0)
        + 1;

    // Removes one link by id and clears its endpoint references on both nodes.
    fn drop_link(nodes: &mut Vec<Value>, links: &mut Vec<Value>, link_id: &str) {
        let Some(index) = links
            .iter()
            .position(|l| link_parts(l).is_some_and(|p| p.0 == link_id))
        else {
            return;
        };
        let Some((_, origin_id, origin_slot, target_id, _)) = link_parts(&links[index]) else {
            return;
        };
        links.remove(index);
        fn node_at<'a>(nodes: &'a mut Vec<Value>, id: &str) -> Option<&'a mut Value> {
            let pos = nodes
                .iter()
                .position(|n| n.get("id").and_then(id_str).as_deref() == Some(id))?;
            nodes.get_mut(pos)
        }
        if let Some(origin) = node_at(nodes, &origin_id) {
            if let Some(output) = origin
                .get_mut("outputs")
                .and_then(Value::as_array_mut)
                .and_then(|outs| outs.get_mut(origin_slot))
            {
                if let Some(list) = output.get_mut("links").and_then(Value::as_array_mut) {
                    list.retain(|item| id_str(item).as_deref() != Some(link_id));
                }
            }
        }
        if let Some(target) = node_at(nodes, &target_id) {
            if let Some(inputs) = target.get_mut("inputs").and_then(Value::as_array_mut) {
                for inp in inputs.iter_mut() {
                    if inp.get("link").and_then(id_str).as_deref() == Some(link_id) {
                        inp.as_object_mut()
                            .map(|o| o.insert("link".into(), Value::Null));
                    }
                }
            }
        }
    }

    // Removed loaders take every link that touches them along.
    let mut detached: HashSet<String> = HashSet::new();
    {
        // Take both arrays out so they can be borrowed mutably at once.
        let mut nodes_val = graph.remove("nodes").unwrap_or_else(|| json!([]));
        let mut links_val = graph.remove("links").unwrap_or_else(|| json!([]));
        let (Some(nodes_arr), Some(links_arr)) =
            (nodes_val.as_array_mut(), links_val.as_array_mut())
        else {
            graph.insert("nodes".into(), nodes_val);
            graph.insert("links".into(), links_val);
            return;
        };
        // Collect first; borrows stay disjoint this way.
        let touching: Vec<String> = links_arr
            .iter()
            .filter_map(link_parts)
            .filter(|p| removed.contains(&p.1) || removed.contains(&p.3))
            .map(|p| {
                if removed.contains(&p.1) {
                    detached.insert(format!("{}:{}", p.3, p.4));
                }
                p.0
            })
            .collect();
        for link_id in touching {
            drop_link(nodes_arr, links_arr, &link_id);
        }
        nodes_arr.retain(|n| {
            n.get("id")
                .and_then(id_str)
                .is_some_and(|id| !removed.contains(&id))
        });
        graph.insert("nodes".into(), nodes_val);
        graph.insert("links".into(), links_val);
    }

    // New loaders sit below the node their model comes from.
    let mut stacked = 0usize;
    for id in &added {
        let node = &prompt[id];
        let Some(definition) = definitions.get(&node.class_type) else {
            continue;
        };
        let declared = declared_inputs(Some(definition));
        let mut stub = serde_json::Map::new();
        stub.insert("id".into(), json!(id));
        stub.insert("type".into(), json!(node.class_type));
        let widgets = widget_keys_for_ui_node(&stub, definitions);
        let widget_set: HashSet<&String> = widgets.iter().collect();
        let sockets: Vec<(String, DeclaredInput)> = declared
            .into_iter()
            .filter(|(k, _)| !widget_set.contains(k))
            .collect();
        let source_id = node
            .inputs
            .get("model")
            .and_then(|v| as_link(v, prompt))
            .map(|l| l.0);
        let source = source_id.as_deref().and_then(|sid| {
            graph
                .get("nodes")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .find(|n| n.get("id").and_then(id_str).as_deref() == Some(sid))
                })
        });
        let [x, y] = point_pair(source.and_then(|s| s.get("pos")), [0.0, 0.0]);
        let [_, height] = point_pair(source.and_then(|s| s.get("size")), [315.0, 98.0]);

        let node_id_value = if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
            id.parse::<u64>()
                .map(|n| json!(n))
                .unwrap_or_else(|_| json!(id))
        } else {
            json!(id)
        };
        let title = node
            ._meta
            .as_ref()
            .and_then(|m| m.title.clone())
            .unwrap_or_else(|| node.class_type.clone());
        let inputs_json: Vec<Value> = sockets
            .iter()
            .map(|(key, decl)| {
                json!({ "name": key, "type": socket_type_name(&decl.kind), "link": null })
            })
            .collect();
        let outputs_json: Vec<Value> = definition
            .output
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(|(slot, t)| json!({ "name": t, "type": t, "links": [], "slot_index": slot }))
            .collect();
        let widgets_json: Vec<Value> = widgets
            .iter()
            .map(|key| node.inputs.get(key).cloned().unwrap_or(Value::Null))
            .collect();
        let order = graph
            .get("nodes")
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        let new_node = json!({
            "id": node_id_value,
            "type": node.class_type,
            "title": title,
            "pos": [x, y + height + 60.0 + stacked as f64 * 160.0],
            "size": [315.0, if sockets.len() > 1 { 126.0 } else { 82.0 }],
            "flags": {},
            "order": order,
            "mode": 0,
            "inputs": inputs_json,
            "outputs": outputs_json,
            "properties": { "Node name for S&R": node.class_type },
            "widgets_values": widgets_json,
        });
        stacked += 1;
        if let Some(arr) = graph.get_mut("nodes").and_then(Value::as_array_mut) {
            arr.push(new_node);
        }
    }

    // Inputs that now read from a new loader, belong to one, or lost their source are
    // reconnected as the prompt says.
    let node_ids: HashSet<String> = graph
        .get("nodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|n| n.get("id").and_then(id_str))
                .collect()
        })
        .unwrap_or_default();
    let mut additions: Vec<(String, usize, String, usize)> = Vec::new();
    for (id, node) in prompt {
        if !node_ids.contains(id) {
            continue;
        }
        let target = graph
            .get("nodes")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|n| n.get("id").and_then(id_str).as_deref() == Some(id.as_str()))
            });
        let Some(inputs) = target
            .and_then(|t| t.get("inputs"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for (slot, inp) in inputs.iter().enumerate() {
            let Some(name) = inp.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(value) = node.inputs.get(name) else {
                continue;
            };
            let Some((src, src_slot)) = as_link(value, prompt) else {
                continue;
            };
            if !added.contains(id)
                && !added.contains(&src)
                && !detached.contains(&format!("{id}:{slot}"))
            {
                continue;
            }
            if !node_ids.contains(&src) {
                continue;
            }
            additions.push((id.clone(), slot, src, src_slot));
        }
    }

    {
        let mut nodes_val = graph.remove("nodes").unwrap_or_else(|| json!([]));
        let mut links_val = graph.remove("links").unwrap_or_else(|| json!([]));
        let (Some(nodes_arr), Some(links_arr)) =
            (nodes_val.as_array_mut(), links_val.as_array_mut())
        else {
            graph.insert("nodes".into(), nodes_val);
            graph.insert("links".into(), links_val);
            return;
        };
        for (target_id, slot, src, src_slot) in additions {
            // Drop the existing link on that input, if any.
            let existing = nodes_arr
                .iter()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(target_id.as_str()))
                .and_then(|t| t.get("inputs"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.get(slot))
                .and_then(|inp| inp.get("link"))
                .and_then(id_str);
            if let Some(old) = existing {
                drop_link(nodes_arr, links_arr, &old);
            }
            let link_id = next_link;
            next_link += 1;
            let link_type = nodes_arr
                .iter()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(src.as_str()))
                .and_then(|o| o.get("outputs"))
                .and_then(Value::as_array)
                .and_then(|outs| outs.get(src_slot))
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| {
                    nodes_arr
                        .iter()
                        .find(|n| {
                            n.get("id").and_then(id_str).as_deref() == Some(target_id.as_str())
                        })
                        .and_then(|t| t.get("inputs"))
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.get(slot))
                        .and_then(|inp| inp.get("type"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                })
                .unwrap_or_else(|| "*".to_string());
            let origin_id_value = nodes_arr
                .iter()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(src.as_str()))
                .and_then(|n| n.get("id"))
                .cloned()
                .unwrap_or_else(|| json!(src));
            let target_id_value = nodes_arr
                .iter()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(target_id.as_str()))
                .and_then(|n| n.get("id"))
                .cloned()
                .unwrap_or_else(|| json!(target_id));
            links_arr.push(if as_objects {
                json!({
                    "id": link_id,
                    "origin_id": origin_id_value,
                    "origin_slot": src_slot,
                    "target_id": target_id_value,
                    "target_slot": slot,
                    "type": link_type,
                })
            } else {
                json!([
                    link_id,
                    origin_id_value,
                    src_slot,
                    target_id_value,
                    slot,
                    link_type
                ])
            });
            if let Some(target) = nodes_arr
                .iter_mut()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(target_id.as_str()))
            {
                if let Some(inp) = target
                    .get_mut("inputs")
                    .and_then(Value::as_array_mut)
                    .and_then(|arr| arr.get_mut(slot))
                    .and_then(Value::as_object_mut)
                {
                    inp.insert("link".into(), json!(link_id));
                }
            }
            if let Some(origin) = nodes_arr
                .iter_mut()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(src.as_str()))
            {
                if let Some(output) = origin
                    .get_mut("outputs")
                    .and_then(Value::as_array_mut)
                    .and_then(|outs| outs.get_mut(src_slot))
                    .and_then(Value::as_object_mut)
                {
                    let links_entry = output
                        .entry("links".to_string())
                        .or_insert_with(|| json!([]));
                    if !links_entry.is_array() {
                        *links_entry = json!([]);
                    }
                    if let Some(l) = links_entry.as_array_mut() {
                        l.push(json!(link_id));
                    }
                }
            }
        }
        graph.insert("nodes".into(), nodes_val);
        graph.insert("links".into(), links_val);
    }

    let last_node = [graph.get("last_node_id").map(counter).unwrap_or(0)]
        .into_iter()
        .chain(
            graph
                .get("nodes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|n| n.get("id").map(counter))
                .collect::<Vec<_>>(),
        )
        .max()
        .unwrap_or(0);
    if graph.contains_key("last_node_id") {
        graph.insert("last_node_id".into(), json!(last_node));
    }
    if graph.contains_key("last_link_id") {
        graph.insert("last_link_id".into(), json!(next_link - 1));
    }
    if let Some(state) = graph.get_mut("state").and_then(Value::as_object_mut) {
        if state.contains_key("lastNodeId") {
            let current = state.get("lastNodeId").map(counter).unwrap_or(0);
            state.insert("lastNodeId".into(), json!(current.max(last_node)));
        }
        if state.contains_key("lastLinkId") {
            state.insert("lastLinkId".into(), json!(next_link - 1));
        }
    }
}

/// The result of writing a run prompt back into its source editor workflow.
#[derive(Clone, Debug)]
pub struct PatchedGraph {
    pub graph: Value,
    pub verified: bool,
}

/// Writes the current input values back into a copy of the original editor workflow,
/// keeping its layout, groups and notes. `verified` is true only when converting the
/// patched graph reproduces `prompt` exactly, so a file the app cannot map safely is
/// never saved.
pub fn patch_editor_graph(
    original: &Value,
    prompt: &Prompt,
    definitions: &NodeDefinitions,
) -> PatchedGraph {
    let prompt_value = match serde_json::to_value(prompt) {
        Ok(v) => v,
        Err(_) => {
            return PatchedGraph {
                graph: original.clone(),
                verified: false,
            };
        }
    };
    if canonical_json(original).is_err()
        || canonical_json(&prompt_value).is_err()
        || !is_editor_graph(original)
    {
        return PatchedGraph {
            graph: original.clone(),
            verified: false,
        };
    }
    let mut graph = original.clone();
    let graph_obj = match graph.as_object_mut() {
        Some(obj) => obj,
        None => {
            return PatchedGraph {
                graph: original.clone(),
                verified: false,
            };
        }
    };
    mirror_lora_structure(graph_obj, prompt, definitions);

    // Widget and primitive-node write-back.
    let link_origin: HashMap<String, String> = graph_obj
        .get("links")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|l| link_parts(l).map(|p| (p.0, p.1)))
        .collect();
    let primitive_sources: HashSet<String> = graph_obj
        .get("nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| n.get("type").and_then(Value::as_str) == Some("PrimitiveNode"))
        .filter_map(|n| n.get("id").and_then(id_str))
        .collect();

    if let Some(nodes_arr) = graph_obj.get_mut("nodes").and_then(Value::as_array_mut) {
        for node in nodes_arr.iter_mut() {
            let Some(obj) = node.as_object_mut() else {
                continue;
            };
            let Some(id) = obj.get("id").and_then(id_str) else {
                continue;
            };
            let node_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
            if UI_ONLY.contains(&node_type) {
                continue;
            }
            let Some(target) = prompt.get(&id) else {
                continue;
            };
            let editable = |key: &str| -> bool {
                target
                    .inputs
                    .get(key)
                    .is_some_and(|v| as_link(v, prompt).is_none())
            };
            match obj.get("widgets_values") {
                Some(Value::Array(_)) => {
                    let keys = widget_keys_for_ui_node(obj, definitions);
                    if let Some(values) =
                        obj.get_mut("widgets_values").and_then(Value::as_array_mut)
                    {
                        let mut cursor = 0usize;
                        for key in &keys {
                            if key == "upload" {
                                if cursor < values.len() {
                                    cursor += 1;
                                }
                                continue;
                            }
                            if cursor >= values.len() {
                                continue;
                            }
                            if editable(key) {
                                values[cursor] = target.inputs[key].clone();
                            }
                            cursor += 1;
                            if key.to_ascii_lowercase().contains("seed")
                                && values
                                    .get(cursor)
                                    .and_then(Value::as_str)
                                    .is_some_and(|m| SEED_MODES.contains(&m))
                            {
                                cursor += 1;
                            }
                        }
                    }
                }
                Some(Value::Object(_)) => {
                    let updates: Vec<(String, Value)> = obj
                        .get("widgets_values")
                        .and_then(Value::as_object)
                        .map(|m| {
                            m.keys()
                                .filter(|k| editable(k))
                                .map(|k| (k.clone(), target.inputs[k].clone()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(map) = obj.get_mut("widgets_values").and_then(Value::as_object_mut)
                    {
                        for (k, v) in updates {
                            map.insert(k, v);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // A widget driven by a primitive node takes its value from that node. Applied in a
    // second pass since the primitive node may sit anywhere in the nodes array.
    let mut primitive_writes: Vec<(String, Value)> = Vec::new();
    if let Some(nodes_arr) = graph_obj.get("nodes").and_then(Value::as_array) {
        for node in nodes_arr {
            let Some(obj) = node.as_object() else {
                continue;
            };
            let Some(id) = obj.get("id").and_then(id_str) else {
                continue;
            };
            let node_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
            if UI_ONLY.contains(&node_type) {
                continue;
            }
            let Some(target) = prompt.get(&id) else {
                continue;
            };
            let Some(inputs) = obj.get("inputs").and_then(Value::as_array) else {
                continue;
            };
            for inp in inputs.iter().filter_map(Value::as_object) {
                let Some(name) = inp.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let Some(link_id) = inp.get("link").and_then(id_str) else {
                    continue;
                };
                let editable = target
                    .inputs
                    .get(name)
                    .is_some_and(|v| as_link(v, prompt).is_none());
                if !editable {
                    continue;
                }
                let Some(origin) = link_origin.get(&link_id) else {
                    continue;
                };
                if primitive_sources.contains(origin) {
                    primitive_writes.push((origin.clone(), target.inputs[name].clone()));
                }
            }
        }
    }
    if let Some(nodes_arr) = graph_obj.get_mut("nodes").and_then(Value::as_array_mut) {
        for (origin_id, value) in primitive_writes {
            if let Some(source) = nodes_arr
                .iter_mut()
                .find(|n| n.get("id").and_then(id_str).as_deref() == Some(origin_id.as_str()))
            {
                if let Some(first) = source
                    .get_mut("widgets_values")
                    .and_then(Value::as_array_mut)
                    .and_then(|arr| arr.first_mut())
                {
                    *first = value;
                }
            }
        }
    }

    let verified = match ui_to_prompt(&graph, definitions) {
        Ok((check, issues)) => {
            issues.is_empty()
                && canonical_json(&serde_json::to_value(&check).unwrap_or_default())
                    .ok()
                    .as_deref()
                    == canonical_json(&prompt_value).ok().as_deref()
        }
        Err(_) => false,
    };
    PatchedGraph { graph, verified }
}

pub fn import_workflow(
    raw: &Value,
    name: &str,
    definitions: &NodeDefinitions,
    source: WorkflowSource,
    server: Option<String>,
) -> Result<Workflow, String> {
    canonical_json(raw)?;
    let obj = raw.as_object().ok_or("Choose a ComfyUI JSON workflow.")?;
    let clean_name = name
        .strip_suffix(".json")
        .or_else(|| name.strip_suffix(".JSON"))
        .unwrap_or(name)
        .to_string();

    let opens_in_app_mode = obj
        .get("extra")
        .and_then(Value::as_object)
        .and_then(|e| e.get("linearMode").or_else(|| e.get("appMode")))
        .is_some();

    let (prompt, issues, original) = if obj.get("nodes").is_some_and(Value::is_array) {
        let (p, mut iss) = ui_to_prompt(raw, definitions)?;
        if p.is_empty() {
            iss.push("This workflow needs API-format export before it can run.".into());
        }
        (p, iss, Some(raw.clone()))
    } else {
        let target = obj.get("prompt").unwrap_or(raw);
        (validate_prompt(target)?, Vec::new(), None)
    };

    Ok(Workflow {
        id: Uuid::new_v4().to_string(),
        name: clean_name,
        source,
        prompt,
        original,
        issues,
        pinned: Vec::new(),
        bypassed: Vec::new(),
        updated: 0,
        server,
        server_file: None,
        server_revision: None,
        synced_hash: None,
        opens_in_app_mode,
    })
}

pub fn hash_prompt(prompt: &Prompt) -> Result<String, String> {
    let val = serde_json::to_value(prompt).map_err(|e| e.to_string())?;
    saved_state_signature(&val)
}

pub fn hash_workflow_state(workflow: &Workflow) -> Result<String, String> {
    if workflow
        .server_file
        .as_deref()
        .is_some_and(|f| f.starts_with(&format!("{RECIPE_DIR}/")))
    {
        let pinned: BTreeSet<&String> = workflow.pinned.iter().collect();
        let bypassed: BTreeSet<&String> = workflow.bypassed.iter().collect();
        let combined = json!({
            "prompt": workflow.prompt,
            "pinned": pinned,
            "bypassed": bypassed,
        });
        saved_state_signature(&combined)
    } else {
        hash_prompt(&workflow.prompt)
    }
}

pub fn has_unsaved_edits(workflow: &Workflow) -> bool {
    if workflow.server_file.is_none() {
        return false;
    }
    if !is_saved_state_signature(workflow.synced_hash.as_deref()) {
        return true;
    }
    match hash_workflow_state(workflow) {
        Ok(cur) => Some(cur.as_str()) != workflow.synced_hash.as_deref(),
        Err(_) => true,
    }
}

fn is_prompt_text_key(key: &str) -> bool {
    matches!(
        key,
        "text" | "prompt" | "positive" | "negative" | "negative_prompt" | "text_g" | "text_l" | "clip_l" | "t5xxl"
    )
}

fn text_sources(prompt: &Prompt, sampler_input: &str) -> HashSet<String> {
    let mut results = HashSet::new();
    let mut pending = Vec::new();
    for node in prompt.values() {
        let lower = node.class_type.to_ascii_lowercase();
        let is_sampler = lower.contains("sampler");
        let is_guider = lower.contains("guider");
        if is_sampler || is_guider {
            let mut keys: Vec<&str> = vec![sampler_input];
            if is_guider && sampler_input == "positive" {
                keys.extend(["conditioning", "cond1", "cond2"]);
            }
            for key in keys {
                if let Some(val) = node.inputs.get(key) {
                    if let Some((src_id, _)) = as_link(val, prompt) {
                        pending.push(src_id);
                    }
                }
            }
        }
    }
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(node) = prompt.get(&id) else {
            continue;
        };
        if node.inputs.iter().any(|(k, v)| {
            (is_prompt_text_key(k) || matches!(k.as_str(), "value" | "string")) && v.is_string()
        }) {
            results.insert(id.clone());
        }
        for val in node.inputs.values() {
            if let Some((src, _)) = as_link(val, prompt) {
                pending.push(src);
            }
        }
    }
    results
}

fn is_sampling_key(key: &str) -> bool {
    const KEYS: [&str; 14] = [
        "seed",
        "steps",
        "cfg",
        "sampler",
        "scheduler",
        "denoise",
        "strength",
        "ckpt_name",
        "unet_name",
        "clip_name",
        "vae_name",
        "lora_name",
        "model_name",
        "guidance",
    ];
    KEYS.iter().any(|pat| key.contains(pat))
}

/// Combo inputs ComfyUI renders as dropdowns. When the server is offline there are no
/// node definitions, but these keys must still classify as selects so the inspector
/// does not offer a free-text field for model or sampler names.
const KNOWN_COMBO_KEYS: [&str; 12] = [
    "ckpt_name",
    "unet_name",
    "vae_name",
    "clip_name",
    "clip_name1",
    "clip_name2",
    "lora_name",
    "sampler_name",
    "scheduler",
    "model_name",
    "control_net_name",
    "upscale_model",
];

/// Deliberate, human-first ordering of controls inside one node. Prompt fields lead,
/// then model and loader names, sizes, and sampling. Unknown keys sort after known
/// ones, then by node id and key for stability.
fn control_order_key(control: &Control) -> (usize, &str, &str) {
    let rank = match (control.group, control.key.as_str(), control.label.as_str()) {
        (ControlGroup::Prompt, _, "Prompt") => 0,
        (ControlGroup::Prompt, _, "Negative prompt") => 1,
        (ControlGroup::Prompt, _, _) => 2,
        (_, "ckpt_name", _) => 10,
        (_, "unet_name", _) => 11,
        (_, "clip_name", _) => 12,
        (_, "clip_name1", _) => 13,
        (_, "clip_name2", _) => 14,
        (_, "vae_name", _) => 15,
        (_, "lora_name", _) => 16,
        (_, "strength_model", _) => 17,
        (_, "strength_clip", _) => 18,
        (_, "width", _) => 20,
        (_, "height", _) => 21,
        (_, "batch_size", _) => 22,
        (_, "length", _) => 23,
        (_, "frames", _) => 24,
        (_, "frame_rate", _) => 25,
        (_, "steps", _) => 30,
        (_, "cfg", _) => 31,
        (_, "sampler_name", _) => 32,
        (_, "scheduler", _) => 33,
        (_, "seed", _) => 34,
        (_, "noise_seed", _) => 35,
        (_, "denoise", _) => 36,
        (_, "guidance", _) => 37,
        (ControlGroup::Sampling, _, _) => 40,
        _ => 50,
    };
    (rank, &control.node_id, &control.key)
}

pub fn controls_for(prompt: &Prompt, definitions: &NodeDefinitions) -> Vec<Control> {
    let positives = text_sources(prompt, "positive");
    let negatives = text_sources(prompt, "negative");
    let style_node = split_prompt(prompt).map(|s| s.style_node);
    let mut controls = Vec::new();

    // Sort node IDs numerically when possible so controls stay in natural node order.
    let mut ids: Vec<&String> = prompt.keys().collect();
    ids.sort_by(|a, b| match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    });

    for id in ids {
        let node = &prompt[id];
        let def = definitions.get(&node.class_type);
        let declared: HashMap<String, DeclaredInput> = declared_inputs(def).into_iter().collect();

        for (key, value) in &node.inputs {
            if as_link(value, prompt).is_some() {
                continue;
            }
            let decl = declared.get(key);
            let choices = decl
                .and_then(|d| d.kind.as_array())
                .cloned()
                .unwrap_or_default();
            let offline_combo = choices.is_empty() && KNOWN_COMBO_KEYS.contains(&key.as_str());
            let mut kind = if !choices.is_empty() {
                ControlKind::Select
            } else if offline_combo {
                ControlKind::Select
            } else if value.is_number() {
                ControlKind::Number
            } else if value.is_boolean() {
                ControlKind::Boolean
            } else if value.is_string() {
                ControlKind::Text
            } else {
                ControlKind::Json
            };

            let mut group = ControlGroup::Other;
            let mut label = humanize(key);

            if key == "image" && node.class_type.to_ascii_lowercase().contains("loadimage") {
                group = ControlGroup::ReferenceImages;
                kind = ControlKind::Image;
            } else if (is_prompt_text_key(key)
                || (matches!(key.as_str(), "value" | "string")
                    && (positives.contains(id) || negatives.contains(id))))
                && value.is_string()
            {
                group = ControlGroup::Prompt;
                label = if style_node.as_ref() == Some(id) {
                    "Style".into()
                } else if key == "negative_prompt" {
                    "Negative prompt".into()
                } else if positives.contains(id) {
                    "Prompt".into()
                } else if negatives.contains(id) {
                    "Negative prompt".into()
                } else {
                    node._meta
                        .as_ref()
                        .and_then(|m| m.title.clone())
                        .unwrap_or_else(|| humanize(key))
                };
            } else if matches!(
                key.as_str(),
                "width" | "height" | "batch_size" | "length" | "frames" | "frame_rate"
            ) {
                group = ControlGroup::Image;
            } else if is_sampling_key(key) {
                group = ControlGroup::Sampling;
            }

            let node_title = node
                ._meta
                .as_ref()
                .and_then(|m| m.title.clone())
                .or_else(|| def.and_then(|d| d.display_name.clone()))
                .unwrap_or_else(|| node.class_type.clone());

            controls.push(Control {
                id: format!("{id}:{key}"),
                node_id: id.clone(),
                node_title,
                key: key.clone(),
                label,
                value: value.clone(),
                kind,
                group,
                options: choices,
                min: decl
                    .and_then(|d| d.options.get("min"))
                    .and_then(Value::as_f64),
                max: decl
                    .and_then(|d| d.options.get("max"))
                    .and_then(Value::as_f64),
                step: decl
                    .and_then(|d| d.options.get("step"))
                    .and_then(Value::as_f64),
            });
        }
    }

    controls.sort_by(|a, b| control_order_key(a).cmp(&control_order_key(b)));
    controls
}

/// True when the workflow loads at least one reference image through a `LoadImage`
/// node, so img2img or reference-image workflows can offer image inputs.
pub fn has_image_input(prompt: &Prompt) -> bool {
    prompt.values().any(|node| {
        node.class_type.to_ascii_lowercase().contains("loadimage")
            && node.inputs.get("image").is_some_and(Value::is_string)
    })
}

/// `_meta.title` of the node holding a workflow's own style text (artist, quality and
/// style LoRA tags) in a two-part positive prompt.
pub const STYLE_PROMPT_TITLE: &str = "Style prompt";
/// `_meta.title` of the node holding the person's own part of a two-part prompt.
pub const YOUR_PROMPT_TITLE: &str = "Your prompt";

/// A two-part positive prompt: the workflow's style text and the person's own text,
/// each in its own string node. The graph joins them itself (for example with
/// `StringConcatenate`); the app only fills the two values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitPrompt {
    pub style_node: String,
    pub style: String,
    pub your_node: String,
    pub yours: String,
}

/// The node with this exact title (trimmed, any case) and a literal string `value`,
/// when exactly one node qualifies.
fn titled_value_node<'a>(prompt: &'a Prompt, title: &str) -> Option<(&'a String, &'a str)> {
    let mut found = prompt.iter().filter_map(|(id, node)| {
        let t = node._meta.as_ref()?.title.as_deref()?;
        if !t.trim().eq_ignore_ascii_case(title) {
            return None;
        }
        node.inputs.get("value")?.as_str().map(|v| (id, v))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The "Style prompt" and "Your prompt" pair, when the workflow has both. A workflow
/// without the pair (or with duplicates) returns `None` and keeps the one-field prompt.
pub fn split_prompt(prompt: &Prompt) -> Option<SplitPrompt> {
    let (style_node, style) = titled_value_node(prompt, STYLE_PROMPT_TITLE)?;
    let (your_node, yours) = titled_value_node(prompt, YOUR_PROMPT_TITLE)?;
    (style_node != your_node).then(|| SplitPrompt {
        style_node: style_node.clone(),
        style: style.to_string(),
        your_node: your_node.clone(),
        yours: yours.to_string(),
    })
}

/// Fill the two parts of a split prompt. `None` leaves that part as it is. Returns
/// false (and changes nothing) when the workflow has no pair.
pub fn fill_split_prompt(prompt: &mut Prompt, style: Option<&str>, yours: Option<&str>) -> bool {
    let Some(split) = split_prompt(prompt) else {
        return false;
    };
    for (node, text) in [(&split.style_node, style), (&split.your_node, yours)] {
        if let (Some(text), Some(n)) = (text, prompt.get_mut(node)) {
            n.inputs.insert("value".into(), Value::String(text.to_string()));
        }
    }
    true
}

pub fn prompt_text(prompt: &Prompt) -> String {
    if let Some(split) = split_prompt(prompt) {
        return split.yours;
    }
    let controls = controls_for(prompt, &NodeDefinitions::new());
    controls
        .iter()
        .find(|c| c.label == "Prompt")
        .or_else(|| {
            controls
                .iter()
                .find(|c| c.group == ControlGroup::Prompt && c.label != "Negative prompt")
        })
        .and_then(|c| c.value.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn negative_prompt_text(prompt: &Prompt) -> Option<(String, String, String)> {
    let controls = controls_for(prompt, &NodeDefinitions::new());
    controls
        .into_iter()
        .find(|c| c.label == "Negative prompt")
        .map(|c| {
            let txt = c.value.as_str().unwrap_or("").to_string();
            (c.node_id, c.key, txt)
        })
}

pub fn primary_prompt_target(prompt: &Prompt) -> Option<(String, String, String)> {
    if let Some(split) = split_prompt(prompt) {
        return Some((split.your_node, "value".into(), split.yours));
    }
    let controls = controls_for(prompt, &NodeDefinitions::new());
    controls
        .iter()
        .find(|c| c.label == "Prompt")
        .or_else(|| {
            controls
                .iter()
                .find(|c| c.group == ControlGroup::Prompt && c.label != "Negative prompt")
        })
        .map(|c| {
            let txt = c.value.as_str().unwrap_or("").to_string();
            (c.node_id.clone(), c.key.clone(), txt)
        })
}

pub fn with_input(prompt: &Prompt, node_id: &str, key: &str, value: Value) -> Prompt {
    let mut next = prompt.clone();
    if let Some(node) = next.get_mut(node_id) {
        node.inputs.insert(key.to_string(), value);
    }
    next
}

pub fn run_prompt(prompt: &Prompt, seed_mode: SeedMode, iteration: u64) -> Prompt {
    let mut next = prompt.clone();
    let mut rng = rand::rng();
    for node in next.values_mut() {
        for (key, value) in &mut node.inputs {
            if matches!(key.as_str(), "seed" | "noise_seed") && value.is_number() {
                match seed_mode {
                    SeedMode::Random => {
                        let seed: u64 = rng.random::<u64>() & 0x000f_ffff_ffff_ffff;
                        *value = json!(seed);
                    }
                    SeedMode::Increment => {
                        if let Some(cur) = value.as_u64() {
                            *value = json!(cur.saturating_add(iteration));
                        } else if let Some(cur) = value.as_i64() {
                            *value = json!(cur.saturating_add(iteration as i64));
                        }
                    }
                    SeedMode::Fixed => {}
                }
            }
        }
    }
    next
}

pub fn bypass_nodes(
    prompt: &Prompt,
    ids: &[String],
    definitions: &NodeDefinitions,
) -> Result<Prompt, String> {
    let skip: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| prompt.contains_key(*id))
        .collect();
    if skip.is_empty() {
        return Ok(prompt.clone());
    }
    let mut resolved: HashMap<(String, usize), (String, usize)> = HashMap::new();

    let pass_through = |initial: (String, usize),
                        resolved: &mut HashMap<(String, usize), (String, usize)>|
     -> Result<(String, usize), String> {
        let mut link = initial;
        let mut path = Vec::new();
        let mut seen = HashSet::new();
        while skip.contains(link.0.as_str()) {
            if let Some(cached) = resolved.get(&link) {
                link = cached.clone();
                break;
            }
            let (id, slot) = link.clone();
            if !seen.insert(id.clone()) {
                return Err(format!(
                    "Cannot bypass node #{id}: its connections contain a cycle. Turn the node back on."
                ));
            }
            path.push((id.clone(), slot));
            let node = &prompt[&id];
            let def = definitions.get(&node.class_type);
            let declared: HashMap<String, DeclaredInput> =
                declared_inputs(def).into_iter().collect();
            let linked_inputs: Vec<(&String, (String, usize))> = node
                .inputs
                .iter()
                .filter_map(|(k, v)| as_link(v, prompt).map(|l| (k, l)))
                .collect();
            let chosen = if let Some(outputs) = def.and_then(|d| d.output.as_ref()) {
                let out_type = outputs.get(slot);
                let matches: Vec<&(String, usize)> = linked_inputs
                    .iter()
                    .filter(|(k, _)| {
                        out_type.is_some()
                            && declared.get(*k).and_then(|d| d.kind.as_str())
                                == out_type.map(String::as_str)
                    })
                    .map(|(_, l)| l)
                    .collect();
                if matches.len() == 1 {
                    Some(matches[0].clone())
                } else {
                    None
                }
            } else {
                linked_inputs.get(slot).map(|(_, l)| l.clone())
            };
            let Some(next_link) = chosen else {
                return Err(format!(
                    "Cannot bypass {} #{id}: output {slot} has no unambiguous matching input. Turn the node back on.",
                    node.class_type
                ));
            };
            link = next_link;
        }
        for step in path {
            resolved.insert(step, link.clone());
        }
        Ok(link)
    };

    let mut out = Prompt::new();
    for (id, node) in prompt {
        if skip.contains(id.as_str()) {
            continue;
        }
        let mut inputs = BTreeMap::new();
        for (key, value) in &node.inputs {
            if let Some(link) = as_link(value, prompt) {
                let (src, slot) = pass_through(link, &mut resolved)?;
                inputs.insert(key.clone(), json!([src, slot]));
            } else {
                inputs.insert(key.clone(), value.clone());
            }
        }
        out.insert(
            id.clone(),
            PromptNode {
                class_type: node.class_type.clone(),
                inputs,
                _meta: node._meta.clone(),
            },
        );
    }
    Ok(out)
}

pub fn is_lora_class(class_type: &str, definitions: &NodeDefinitions) -> bool {
    matches!(class_type, "LoraLoader" | "LoraLoaderModelOnly")
        || definitions.get(class_type).is_some_and(|d| {
            d.input
                .required
                .get("lora_name")
                .or_else(|| d.input.optional.get("lora_name"))
                .is_some_and(|s| s.get(0).is_some())
        })
}

pub fn lora_choices(definitions: &NodeDefinitions) -> Vec<String> {
    for loader in ["LoraLoader", "LoraLoaderModelOnly"] {
        if let Some((_, decl)) = declared_inputs(definitions.get(loader))
            .into_iter()
            .find(|(k, _)| k == "lora_name")
        {
            if let Some(arr) = decl.kind.as_array() {
                return arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
            }
        }
    }
    Vec::new()
}

pub fn add_lora(
    prompt: &Prompt,
    definitions: &NodeDefinitions,
    lora_name: &str,
) -> Result<(Prompt, String), String> {
    // Locate the sampler model input and optional CLIP encoder input.
    let sampler_id = prompt
        .iter()
        .find(|(_, n)| {
            let lower = n.class_type.to_ascii_lowercase();
            lower.contains("sampler") || lower.contains("guider")
        })
        .map(|(id, _)| id.clone())
        .ok_or_else(|| {
            "No sampler takes a model here, so there is nowhere to add a LoRA.".to_string()
        })?;

    let model_link = prompt[&sampler_id]
        .inputs
        .get("model")
        .and_then(|v| as_link(v, prompt))
        .ok_or_else(|| "Sampler has no linked model input.".to_string())?;

    let clip_link = prompt
        .values()
        .filter(|n| !is_lora_class(&n.class_type, definitions))
        .find_map(|n| n.inputs.get("clip").and_then(|v| as_link(v, prompt)));

    let use_full = clip_link.is_some() && definitions.contains_key("LoraLoader");
    let loader_type = if use_full {
        "LoraLoader"
    } else if definitions.contains_key("LoraLoaderModelOnly") {
        "LoraLoaderModelOnly"
    } else {
        "LoraLoader"
    };

    let next_id = (prompt
        .keys()
        .filter_map(|k| k.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        + 1)
    .to_string();

    let mut result = Prompt::new();
    for (id, node) in prompt {
        let mut inputs = BTreeMap::new();
        for (k, v) in &node.inputs {
            if let Some(link) = as_link(v, prompt) {
                if link == model_link {
                    inputs.insert(k.clone(), json!([next_id, 0]));
                    continue;
                }
                if use_full && Some(&link) == clip_link.as_ref() {
                    inputs.insert(k.clone(), json!([next_id, 1]));
                    continue;
                }
            }
            inputs.insert(k.clone(), v.clone());
        }
        result.insert(
            id.clone(),
            PromptNode {
                class_type: node.class_type.clone(),
                inputs,
                _meta: node._meta.clone(),
            },
        );
    }

    let mut lora_inputs = BTreeMap::new();
    lora_inputs.insert("model".into(), json!([model_link.0, model_link.1]));
    lora_inputs.insert("lora_name".into(), json!(lora_name));
    lora_inputs.insert("strength_model".into(), json!(1.0));
    if let (true, Some(clip)) = (use_full, clip_link) {
        lora_inputs.insert("clip".into(), json!([clip.0, clip.1]));
        lora_inputs.insert("strength_clip".into(), json!(1.0));
    }

    result.insert(
        next_id.clone(),
        PromptNode {
            class_type: loader_type.into(),
            inputs: lora_inputs,
            _meta: Some(PromptMeta {
                title: Some("Load LoRA".into()),
            }),
        },
    );
    Ok((result, next_id))
}

pub fn remove_lora(
    prompt: &Prompt,
    node_id: &str,
    definitions: &NodeDefinitions,
) -> Result<Prompt, String> {
    let Some(node) = prompt.get(node_id) else {
        return Err(format!("Node #{node_id} does not exist."));
    };
    if !is_lora_class(&node.class_type, definitions) {
        return Err(format!("Node #{node_id} is not a LoRA loader."));
    }
    bypass_nodes(prompt, &[node_id.to_string()], definitions)
}

pub fn apply_output_mode(prompt: &Prompt, mode: OutputMode, workflow_name: &str) -> Prompt {
    apply_output_mode_owned(prompt.clone(), mode, workflow_name)
}
pub fn apply_output_mode_owned(
    mut prompt: Prompt,
    mode: OutputMode,
    workflow_name: &str,
) -> Prompt {
    if mode == OutputMode::Workflow {
        return prompt;
    }
    let from = match mode {
        OutputMode::Save => "PreviewImage",
        OutputMode::Preview => "SaveImage",
        OutputMode::Workflow => unreachable!(),
    };
    if !prompt.values().any(|n| n.class_type == from) {
        return prompt;
    }
    let mut clean_wf = String::new();
    let mut prev_sep = false;
    for ch in workflow_name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
            clean_wf.push(ch);
            prev_sep = false;
        } else if !prev_sep {
            clean_wf.push('_');
            prev_sep = true;
        }
    }
    let trimmed_wf = clean_wf.trim_matches(['.', '_']);
    let prefix = format!(
        "ComfyStudio/{}",
        if trimmed_wf.is_empty() {
            "Studio"
        } else {
            trimmed_wf
        }
    );

    for node in prompt.values_mut() {
        if node.class_type != from {
            continue;
        }
        if mode == OutputMode::Save {
            node.class_type = "SaveImage".into();
            node.inputs.insert("filename_prefix".into(), json!(prefix));
        } else {
            node.class_type = "PreviewImage".into();
            node.inputs.remove("filename_prefix");
        }
    }
    prompt
}

/// Check every node, not just declared outputs. A custom processing node can
/// write files too. Both clients ship the same list of supported classes.
pub fn temporary_prompt(prompt: Prompt, definitions: &NodeDefinitions) -> Result<Prompt, String> {
    const ALLOWED: &str = include_str!("../../../ios/Resources/temporary-nodes.txt");
    let prompt = apply_output_mode_owned(prompt, OutputMode::Preview, "");
    let mut preview = false;
    for node in prompt.values() {
        let class = node.class_type.as_str();
        if class == "PreviewImage" {
            preview = true;
        } else if !ALLOWED.lines().any(|name| name == class)
            || definitions.get(class).is_some_and(|d| d.output_node)
        {
            return Err(format!("Temporary images only. This workflow uses unsupported node {class}."));
        }
        if class.starts_with("LoadImage") {
            let path = node.inputs.get("image").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            if path.is_empty() || path.contains("mado") || path.contains("suki") {
                return Err("Choose a separate source image for this workflow.".into());
            }
        }
    }
    if !preview {
        return Err("This workflow has no temporary image output.".into());
    }
    Ok(prompt)
}

pub fn results_from_history(history: &Value, server: &str) -> Vec<GenerationResult> {
    let Some(entries) = history.as_object() else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for (prompt_id, entry) in entries {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        let Some(prompt_tuple) = entry_obj.get("prompt").and_then(Value::as_array) else {
            continue;
        };
        let Some(outputs) = entry_obj.get("outputs").and_then(Value::as_object) else {
            continue;
        };
        let prompt = prompt_tuple
            .get(2)
            .and_then(|v| validate_prompt(v).ok())
            .unwrap_or_default();
        let extra = prompt_tuple.get(3).and_then(Value::as_object);
        let messages = entry_obj
            .get("status")
            .and_then(Value::as_object)
            .and_then(|s| s.get("messages"))
            .and_then(Value::as_array);

        let start_ts = messages.and_then(|msgs| {
            msgs.iter().find_map(|m| {
                let arr = m.as_array()?;
                (arr.first()?.as_str()? == "execution_start")
                    .then(|| arr.get(1)?.get("timestamp")?.as_u64())?
            })
        });
        let end_ts = messages.and_then(|msgs| {
            msgs.iter().rev().find_map(|m| {
                let arr = m.as_array()?;
                matches!(
                    arr.first()?.as_str()?,
                    "execution_success" | "execution_error"
                )
                .then(|| arr.get(1)?.get("timestamp")?.as_u64())?
            })
        });

        let title = prompt_text(&prompt);
        let studio_wf = extra
            .and_then(|e| e.get("studio_workflow"))
            .and_then(Value::as_str);
        let created = extra
            .and_then(|e| e.get("create_time"))
            .and_then(Value::as_u64)
            .or(start_ts)
            .unwrap_or(0);
        let duration_secs = match (start_ts, end_ts) {
            (Some(s), Some(e)) if e >= s => Some((e - s) as f64 / 1000.0),
            _ => None,
        };

        let (frame_rate, frame_count) = video_meta(&prompt);
        let action = extra
            .and_then(|e| e.get("studio_action"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        for (node_id, output_val) in outputs {
            let Some(output_map) = output_val.as_object() else {
                continue;
            };
            for values in output_map.values() {
                let Some(arr) = values.as_array() else {
                    continue;
                };
                for (index, item) in arr.iter().enumerate() {
                    let Some(obj) = item.as_object() else {
                        continue;
                    };
                    let Some(filename) = obj.get("filename").and_then(Value::as_str) else {
                        continue;
                    };
                    let subfolder = obj
                        .get("subfolder")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let kind = obj
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("output")
                        .to_string();
                    let dimensions =
                        obj.get("metadata")
                            .and_then(Value::as_object)
                            .and_then(|meta| {
                                let w = meta.get("width")?.as_u64()? as u32;
                                let h = meta.get("height")?.as_u64()? as u32;
                                (w > 0 && h > 0).then_some(Dimensions {
                                    width: w,
                                    height: h,
                                })
                            });
                    let media = MediaKind::from_filename(filename);
                    results.push(GenerationResult {
                        id: format!("{server}|{prompt_id}|{node_id}|{subfolder}/{filename}"),
                        prompt_id: prompt_id.clone(),
                        node_id: node_id.clone(),
                        asset: Asset {
                            filename: filename.to_string(),
                            subfolder,
                            kind,
                            revision: Some(prompt_id.clone()),
                        },
                        prompt: prompt.clone(),
                        title: if title.is_empty() {
                            filename.to_string()
                        } else {
                            title.clone()
                        },
                        workflow: studio_wf.unwrap_or("Server history").to_string(),
                        created,
                        duration_secs,
                        dimensions,
                        media,
                        server: server.to_string(),
                        by_studio: studio_wf.is_some(),
                        action,
                        parent: extra
                            .and_then(|e| e.get("studio_parent")?.as_str())
                            .map(str::to_owned),
                        project: extra
                            .and_then(|e| e.get("studio_project")?.as_str())
                            .map(str::to_owned),
                        animated: media == MediaKind::Video
                            || output_map
                                .get("animated")
                                .and_then(|v| v.get(index))
                                .and_then(Value::as_bool)
                                == Some(true),
                        frame_rate,
                        frame_count,
                        input_ref: None,
                    });
                }
            }
        }
    }
    results.sort_by(|a, b| b.created.cmp(&a.created));
    results
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphNodePosition {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphEdge {
    pub from_node: String,
    pub from_slot: usize,
    pub to_node: String,
    pub to_input: String,
    pub to_slot: usize,
    pub data_type: String,
}

/// Computes topological node positions (falling back to editor `pos` coordinates when present)
/// and typed connection wires for the interactive Rune node graph canvas.
pub fn graph_layout(
    workflow: &Workflow,
    definitions: &NodeDefinitions,
) -> (Vec<GraphNodePosition>, Vec<GraphEdge>) {
    let prompt = &workflow.prompt;
    let mut ui_positions: HashMap<String, ([f32; 2], [f32; 2])> = HashMap::new();
    if let Some(orig) = workflow.original.as_ref().and_then(Value::as_object) {
        if let Some(nodes) = orig.get("nodes").and_then(Value::as_array) {
            for raw in nodes.iter().filter_map(Value::as_object) {
                if let Some(id) = raw.get("id").and_then(id_str) {
                    let pos = raw.get("pos").and_then(|p| {
                        let arr = p.as_array()?;
                        Some([arr.first()?.as_f64()? as f32, arr.get(1)?.as_f64()? as f32])
                    });
                    let size = raw.get("size").and_then(|s| {
                        let arr = s.as_array()?;
                        Some([
                            (arr.first()?.as_f64()? as f32).max(240.0),
                            (arr.get(1)?.as_f64()? as f32).max(112.0),
                        ])
                    });
                    if let Some(p) = pos {
                        ui_positions.insert(id, (p, size.unwrap_or([268.0, 148.0])));
                    }
                }
            }
        }
    }

    let mut levels: HashMap<String, usize> = HashMap::new();
    let mut downstream: HashMap<String, Vec<String>> = HashMap::new();
    let mut remaining: HashMap<String, usize> = HashMap::new();
    let mut ready: Vec<String> = Vec::new();

    let mut sorted_ids: Vec<&String> = prompt.keys().collect();
    sorted_ids.sort_by(|a, b| match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    });

    for id in &sorted_ids {
        let node = &prompt[*id];
        let mut sources = BTreeSet::new();
        for val in node.inputs.values() {
            if let Some((src, _)) = as_link(val, prompt) {
                sources.insert(src);
            }
        }
        remaining.insert((*id).clone(), sources.len());
        levels.insert((*id).clone(), 0);
        if sources.is_empty() {
            ready.push((*id).clone());
        }
        for src in sources {
            downstream.entry(src).or_default().push((*id).clone());
        }
    }

    let mut idx = 0usize;
    while idx < ready.len() {
        let id = ready[idx].clone();
        idx += 1;
        let cur_lvl = levels[&id];
        if let Some(targets) = downstream.get(&id) {
            for target in targets {
                let entry = levels.entry(target.clone()).or_insert(0);
                *entry = (*entry).max(cur_lvl + 1);
                if let Some(rem) = remaining.get_mut(target) {
                    *rem = rem.saturating_sub(1);
                    if *rem == 0 {
                        ready.push(target.clone());
                    }
                }
            }
        }
    }

    let mut rows_per_level: HashMap<usize, usize> = HashMap::new();
    let mut positions = Vec::with_capacity(sorted_ids.len());
    let mut edges = Vec::new();

    for id in sorted_ids {
        let node = &prompt[id];
        let def = definitions.get(&node.class_type);
        let widget_count = node
            .inputs
            .values()
            .filter(|v| as_link(v, prompt).is_none())
            .count();
        let link_count = node
            .inputs
            .values()
            .filter(|v| as_link(v, prompt).is_some())
            .count();
        let computed_h = 56.0 + (link_count.max(1) as f32 * 22.0) + (widget_count as f32 * 28.0);

        let (x, y, width, height) = if let Some((pos, size)) = ui_positions.get(id) {
            (pos[0], pos[1], size[0], size[1].max(computed_h))
        } else {
            let lvl = *levels.get(id).unwrap_or(&0);
            let row = *rows_per_level.get(&lvl).unwrap_or(&0);
            rows_per_level.insert(lvl, row + 1);
            (
                48.0 + lvl as f32 * 320.0,
                48.0 + row as f32 * 220.0,
                276.0,
                computed_h,
            )
        };

        positions.push(GraphNodePosition {
            id: id.clone(),
            x,
            y,
            width,
            height,
        });

        let declared: HashMap<String, DeclaredInput> = declared_inputs(def).into_iter().collect();
        let mut slot_idx = 0usize;
        for (key, val) in &node.inputs {
            if let Some((src_id, src_slot)) = as_link(val, prompt) {
                let dtype = declared
                    .get(key)
                    .and_then(|d| d.kind.as_str())
                    .or_else(|| {
                        prompt
                            .get(&src_id)
                            .and_then(|sn| definitions.get(&sn.class_type))
                            .and_then(|sd| sd.output.as_ref())
                            .and_then(|outs| outs.get(src_slot))
                            .map(String::as_str)
                    })
                    .unwrap_or("ANY")
                    .to_string();
                edges.push(GraphEdge {
                    from_node: src_id,
                    from_slot: src_slot,
                    to_node: id.clone(),
                    to_input: key.clone(),
                    to_slot: slot_idx,
                    data_type: dtype,
                });
                slot_idx += 1;
            }
        }
    }

    (positions, edges)
}

/// A starter graph with a two-part positive prompt: "Style prompt" and "Your prompt"
/// joined by `StringConcatenate` into the positive encoder. For tests and QA scenes.
#[doc(hidden)]
pub fn split_prompt_example(id: &str, style: &str, yours: &str) -> Workflow {
    let mut wf = starter_workflow();
    wf.id = id.into();
    wf.name = id.into();
    wf.source = WorkflowSource::Preset;
    let extra = json!({
        "8": { "class_type": "PrimitiveStringMultiline", "inputs": { "value": style }, "_meta": { "title": STYLE_PROMPT_TITLE } },
        "9": { "class_type": "PrimitiveStringMultiline", "inputs": { "value": yours }, "_meta": { "title": YOUR_PROMPT_TITLE } },
        "10": { "class_type": "StringConcatenate", "inputs": { "string_a": ["8", 0], "string_b": ["9", 0], "delimiter": ", " }, "_meta": { "title": "Join prompt" } }
    });
    for (nid, node) in validate_prompt(&extra).expect("split nodes are valid") {
        wf.prompt.insert(nid, node);
    }
    if let Some(enc) = wf.prompt.get_mut("2") {
        enc.inputs.insert("text".into(), json!(["10", 0]));
    }
    wf
}

pub fn starter_workflow() -> Workflow {
    let raw = json!({
        "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": "sd_xl_base_1.0.safetensors" }, "_meta": { "title": "Load Checkpoint" } },
        "2": { "class_type": "CLIPTextEncode", "inputs": { "text": "cinematic architectural courtyard at dusk, warm lantern light, rain reflections on slate stone, 35mm film", "clip": ["1", 1] }, "_meta": { "title": "Positive Prompt" } },
        "3": { "class_type": "CLIPTextEncode", "inputs": { "text": "blurry, watermark, oversaturated, deformed", "clip": ["1", 1] }, "_meta": { "title": "Negative Prompt" } },
        "4": { "class_type": "EmptyLatentImage", "inputs": { "width": 1024, "height": 1024, "batch_size": 1 }, "_meta": { "title": "Empty Latent" } },
        "5": { "class_type": "KSampler", "inputs": { "model": ["1", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["4", 0], "seed": 420819, "steps": 28, "cfg": 6.5, "sampler_name": "dpmpp_2m", "scheduler": "karras", "denoise": 1.0 }, "_meta": { "title": "KSampler" } },
        "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] }, "_meta": { "title": "VAE Decode" } },
        "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "ComfyStudio" }, "_meta": { "title": "Save Image" } }
    });
    let prompt = validate_prompt(&raw).expect("starter workflow is valid");
    Workflow {
        id: "starter-sdxl".into(),
        name: "Text to image".into(),
        source: WorkflowSource::Starter,
        prompt,
        original: None,
        issues: Vec::new(),
        pinned: vec![
            "5:steps".into(),
            "5:cfg".into(),
            "4:width".into(),
            "4:height".into(),
        ],
        bypassed: Vec::new(),
        updated: 0,
        server: None,
        server_file: None,
        server_revision: None,
        synced_hash: None,
        opens_in_app_mode: true,
    }
}

pub fn starter_workflows() -> Vec<Workflow> {
    let mut workflows = vec![starter_workflow()];
    for (id, name, data, pins) in [
        (
            "starter-vary",
            "Image variation",
            include_str!("../starters/vary.json"),
            &["5:denoise", "5:steps"][..],
        ),
        (
            "starter-edit",
            "Image edit",
            include_str!("../starters/edit.json"),
            &["22:guidance", "5:steps"],
        ),
        (
            "starter-upscale",
            "Upscale",
            include_str!("../starters/upscale.json"),
            &["3:scale_by"],
        ),
        (
            "starter-animate",
            "Image to video",
            include_str!("../starters/animate.json"),
            &["12:length", "30:fps", "5:steps"],
        ),
        // MiniMax H3 is the first choice for Create, Edit and Animate whenever the
        // server has its models; the starters above are the fallbacks.
        (
            "starter-h3-create",
            "MiniMax H3 Image",
            include_str!("../starters/h3_create.json"),
            &["5:width", "5:height", "7:steps"],
        ),
        (
            "starter-h3-edit",
            "MiniMax H3 Image edit",
            include_str!("../starters/h3_edit.json"),
            &["7:steps"],
        ),
        (
            "starter-h3-animate",
            "MiniMax H3 image to video",
            include_str!("../starters/h3_animate.json"),
            &["104:length", "9:steps"],
        ),
        // Anima (CircleStone Labs, built on Cosmos-Predict2) is the anime model.
        (
            "starter-anima-dit",
            "Anima",
            include_str!("../starters/anima.json"),
            &["4:width", "4:height", "7:steps", "7:cfg"],
        ),
        // Krea 2 with the Sick Ollie checkpoint. Files and the 9 steps at CFG 1
        // with euler and simple come from the saved workflow on the server,
        // which matches the Sick Ollie model page guidance.
        (
            "starter-krea2-create",
            "Krea 2",
            include_str!("../starters/krea2.json"),
            &["4:width", "4:height", "7:steps", "7:cfg"],
        ),
        // H3 Image from a GGUF build, for when the int8 files don't fit in 32 GB.
        (
            "starter-h3-gguf-create",
            "MiniMax H3 Image (GGUF)",
            include_str!("../starters/h3_create_gguf.json"),
            &["5:width", "5:height", "7:steps"],
        ),
        (
            "starter-h3-gguf-edit",
            "MiniMax H3 Image edit (GGUF)",
            include_str!("../starters/h3_edit_gguf.json"),
            &["7:steps"],
        ),
        // The fallbacks, in the order issue #10 lists them.
        (
            "starter-flux3-create",
            "FLUX 3 Klein",
            include_str!("../starters/flux3_klein.json"),
            &["6:width", "6:height", "7:steps"],
        ),
        (
            "starter-flux3-edit",
            "FLUX 3 Klein edit",
            include_str!("../starters/flux3_klein_edit.json"),
            &["7:steps"],
        ),
        (
            "starter-zimage-create",
            "Z-Image Turbo",
            include_str!("../starters/z_image_turbo.json"),
            &["7:width", "7:height", "8:steps"],
        ),
        (
            "starter-qwen-edit",
            "Qwen Image Edit 2511",
            include_str!("../starters/qwen_edit_2511.json"),
            &["7:steps"],
        ),
        (
            "starter-ltx-animate",
            "LTX-2.5 image to video",
            include_str!("../starters/ltx25_animate.json"),
            &["20:length", "22:frames_number"],
        ),
        (
            "starter-wan22-animate",
            "Wan 2.2 image to video",
            include_str!("../starters/wan22_animate.json"),
            &["12:length"],
        ),
        // Upscale routes: the plain ESRGAN anime model above, then this one with a
        // light Anima pass for detail, and SeedVR2 for photoreal pictures once its
        // custom node is installed.
        (
            "starter-upscale-refine",
            "Upscale and refine",
            include_str!("../starters/upscale_refine.json"),
            &["17:denoise", "3:scale_by"],
        ),
        (
            "starter-seedvr2-upscale",
            "SeedVR2 upscale",
            include_str!("../starters/seedvr2_upscale.json"),
            &["3:resolution"],
        ),
    ] {
        workflows.push(Workflow {
            id: id.into(),
            name: name.into(),
            prompt: serde_json::from_str(data).expect("valid starter"),
            pinned: pins.iter().map(|p| (*p).to_owned()).collect(),
            ..workflows[0].clone()
        });
    }
    for (id, name) in [
        ("starter-qwen21-create", "Qwen Image 2.1"),
        ("starter-qwen21-edit", "Qwen Image 2.1 edit"),
    ] {
        let mut prompt: Prompt = serde_json::from_str(include_str!("../starters/qwen_image_21.json"))
            .expect("valid Qwen Image 2.1 starter");
        if id == "starter-qwen21-edit" {
            prompt.insert("10".into(), PromptNode {
                class_type: "LoadImage".into(),
                inputs: BTreeMap::from([("image".into(), json!(""))]),
                _meta: Some(PromptMeta { title: Some("Source image".into()) }),
            });
            let encoder = prompt.get_mut("5").unwrap();
            encoder.inputs.insert("images.image_1".into(), json!(["10", 0]));
            encoder.inputs.insert("vae".into(), json!(["3", 0]));
        }
        workflows.push(Workflow {
            id: id.into(),
            name: name.into(),
            prompt,
            pinned: vec!["4:width".into(), "4:height".into(), "7:steps".into()],
            ..workflows[0].clone()
        });
    }
    workflows
}

/// Use the six-step adapter only when the server lists the matching model.
/// Reconnecting to a server without it restores the standard 25-step sampler.
pub fn configure_qwen21_speed(prompt: &mut Prompt, defs: &NodeDefinitions) {
    let speed = declared_inputs(defs.get("LoraLoaderModelOnly"))
        .into_iter()
        .find(|(key, _)| key == "lora_name")
        .and_then(|(_, decl)| combo_options(&decl))
        .and_then(|options| options.into_iter().find(|file| {
            file.rsplit(['/', '\\']).next().is_some_and(|name| {
                name.eq_ignore_ascii_case("Qwen-Image-2.1-viggle-turbo-v0.2.1-6step-lora-r128.safetensors")
            })
        }));
    let sampler = prompt.get_mut("7").expect("Qwen starter sampler");
    if let Some(file) = speed {
        sampler.inputs.insert("steps".into(), json!(6));
        sampler.inputs.insert("model".into(), json!(["11", 0]));
        prompt.insert("11".into(), PromptNode {
            class_type: "LoraLoaderModelOnly".into(),
            inputs: BTreeMap::from([
                ("model".into(), json!(["6", 0])),
                ("lora_name".into(), json!(file)),
                ("strength_model".into(), json!(1.0)),
            ]),
            _meta: Some(PromptMeta { title: Some("Qwen Image 2.1 Turbo".into()) }),
        });
    } else {
        sampler.inputs.insert("steps".into(), json!(25));
        sampler.inputs.insert("model".into(), json!(["6", 0]));
        prompt.remove("11");
    }
}

/// Built-in workflows in the order they're offered for a mode: MiniMax H3 first, its
/// GGUF build next, then Anima for anime, then the fallbacks from issue #10, then the
/// older built-ins. Workflows that aren't starters all rank the same.
pub fn starter_preference(id: &str) -> u8 {
    match id {
        x if x.starts_with("starter-h3-gguf-") => 1,
        x if x.starts_with("starter-h3-") => 0,
        "starter-anima-dit" => 2,
        "starter-krea2-create"
        | "starter-flux3-create"
        | "starter-flux3-edit"
        | "starter-ltx-animate" => 3,
        "starter-qwen21-create" | "starter-qwen21-edit" => 3,
        "starter-zimage-create" | "starter-qwen-edit" | "starter-wan22-animate" => 4,
        _ => 5,
    }
}

/// Whether a picture looks like anime or like a photo, from the model that made it
/// and its prompt. `None` when neither says.
pub fn looks_anime(prompt: &Prompt) -> Option<bool> {
    use crate::capabilities::{model_family, ModelFamily::*};
    let name = ["ckpt_name", "unet_name"]
        .into_iter()
        .find_map(|key| prompt.values().find_map(|n| n.inputs.get(key)?.as_str()))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let anime_words = |s: &str| {
        crate::capabilities::contains(
            s,
            &["anime", "manga", "1girl", "1boy", "chibi", "cel shad", "cel-shad"],
        )
    };
    let family = model_family(&name);
    if family == Anima
        || crate::capabilities::contains(&name, &["pony", "illustrious", "noob", "animagine"])
        || anime_words(&name)
        || anime_words(&prompt_text(prompt).to_ascii_lowercase())
    {
        return Some(true);
    }
    matches!(
        family,
        MiniMaxH3Image
            | Flux
            | Flux3
            | FluxKontext
            | Krea2
            | QwenImage
            | QwenEdit
            | ZImage
            | Sd3
            | Sdxl
    )
    .then_some(false)
}

/// Where a built-in Upscale route sits for a picture. Anime pictures take the ESRGAN
/// anime model first and the Anima refine next; photoreal ones take SeedVR2 first,
/// which only runs once its custom node is installed, then the plain model. Pictures
/// that say neither start on the plain model.
pub fn upscale_preference(id: &str, anime: Option<bool>) -> u8 {
    let order: [&str; 3] = match anime {
        Some(true) => [
            "starter-upscale",
            "starter-upscale-refine",
            "starter-seedvr2-upscale",
        ],
        Some(false) => [
            "starter-seedvr2-upscale",
            "starter-upscale",
            "starter-upscale-refine",
        ],
        None => [
            "starter-upscale",
            "starter-seedvr2-upscale",
            "starter-upscale-refine",
        ],
    };
    order
        .iter()
        .position(|o| *o == id)
        .map_or(order.len() as u8, |i| i as u8)
}

pub fn anime_lora_workflow() -> Workflow {
    let raw = json!({
        "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": "anima_xl_v4.safetensors" }, "_meta": { "title": "Load Checkpoint" } },
        "8": { "class_type": "LoraLoader", "inputs": { "model": ["1", 0], "clip": ["1", 1], "lora_name": "ink_wash_lighting.safetensors", "strength_model": 0.85, "strength_clip": 0.85 }, "_meta": { "title": "LoRA: Ink Wash" } },
        "2": { "class_type": "CLIPTextEncode", "inputs": { "text": "1girl, solo, observatory dome, starlight, brass telescope, cel shading, crisp lineart", "clip": ["8", 1] }, "_meta": { "title": "Positive Prompt" } },
        "3": { "class_type": "CLIPTextEncode", "inputs": { "text": "lowres, bad anatomy, text, cropped", "clip": ["8", 1] }, "_meta": { "title": "Negative Prompt" } },
        "4": { "class_type": "EmptyLatentImage", "inputs": { "width": 896, "height": 1152, "batch_size": 1 }, "_meta": { "title": "Portrait Latent" } },
        "5": { "class_type": "KSampler", "inputs": { "model": ["8", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["4", 0], "seed": 918273, "steps": 24, "cfg": 5.5, "sampler_name": "euler", "scheduler": "normal", "denoise": 1.0 }, "_meta": { "title": "KSampler" } },
        "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] }, "_meta": { "title": "VAE Decode" } },
        "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "ComfyStudio/Anima" }, "_meta": { "title": "Save Image" } }
    });
    let prompt = validate_prompt(&raw).expect("anime workflow is valid");
    Workflow {
        id: "starter-anima".into(),
        name: "Anima Portrait + LoRA".into(),
        source: WorkflowSource::Server,
        prompt,
        original: None,
        issues: Vec::new(),
        pinned: vec!["8:strength_model".into(), "5:steps".into()],
        bypassed: Vec::new(),
        updated: 0,
        server: None,
        server_file: Some("workflows/Anima.json".into()),
        server_revision: None,
        synced_hash: None,
        opens_in_app_mode: false,
    }
}


/// A model a node names that the server's list for that input doesn't have.
#[derive(Clone, Debug, PartialEq)]
pub struct MissingModel {
    pub node_id: String,
    /// The loader's class, which with `key` says which models folder it reads.
    pub class_type: String,
    pub key: String,
    pub value: String,
    /// What the server offers for this input; empty when the folder is empty.
    pub options: Vec<String>,
}

fn is_model_input(key: &str) -> bool {
    (key.ends_with("_name") && !key.starts_with("sampler")) || key.starts_with("clip_name")
}

fn combo_options(decl: &DeclaredInput<'_>) -> Option<Vec<String>> {
    let list = decl.kind.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

/// Every model file the graph names that the server can't load. Nothing is reported
/// before the server's node definitions are known.
pub fn missing_models(prompt: &Prompt, defs: &NodeDefinitions) -> Vec<MissingModel> {
    let mut out = Vec::new();
    for (id, node) in prompt {
        let Some(def) = defs.get(&node.class_type) else {
            continue;
        };
        for (key, decl) in declared_inputs(Some(def)) {
            if !is_model_input(&key) {
                continue;
            }
            let Some(value) = node.inputs.get(&key).and_then(Value::as_str) else {
                continue;
            };
            let Some(options) = combo_options(&decl) else {
                continue;
            };
            if !options.iter().any(|o| o == value) {
                out.push(MissingModel {
                    node_id: id.clone(),
                    class_type: node.class_type.clone(),
                    key,
                    value: value.to_owned(),
                    options,
                });
            }
        }
    }
    out
}

/// Points each missing model at one the server has: one of `prefer` when the server
/// lists it, else the first of the same family. A model with no same-family stand-in
/// is left alone and returned, since loading some other model would make nonsense.
pub fn adopt_server_models(
    prompt: &mut Prompt,
    defs: &NodeDefinitions,
    prefer: &[String],
) -> Vec<MissingModel> {
    let mut left = Vec::new();
    // The 2.1 and 2511 graphs require different encoders, VAEs and adapters.
    // A matching filename in a subfolder is safe, a family match alone is not.
    let versioned_qwen = prompt.values().any(|n| {
        matches!(n.class_type.as_str(), "TextEncodeQwenImage21" | "TextEncodeQwenImageEditPlus")
    });
    for m in missing_models(prompt, defs) {
        if versioned_qwen {
            let file = m.value.rsplit(['/', '\\']).next();
            if let Some(found) = m.options.iter().find(|s| s.rsplit(['/', '\\']).next() == file) {
                if let Some(node) = prompt.get_mut(&m.node_id) {
                    node.inputs.insert(m.key, json!(found));
                }
            } else {
                left.push(m);
            }
            continue;
        }
        let family = crate::capabilities::model_family(&m.value);
        if m.class_type == "UpscaleModelLoader" && !m.options.is_empty() {
            // Every file in upscale_models is an upscaler, whatever it's called, so
            // any of them will do. An anime model stays anime when the server has one.
            let anime = |s: &str| s.to_ascii_lowercase().contains("anime");
            let pick = prefer
                .iter()
                .find(|p| m.options.contains(p))
                .or_else(|| m.options.iter().find(|o| anime(o) == anime(&m.value)))
                .unwrap_or(&m.options[0])
                .clone();
            if let Some(node) = prompt.get_mut(&m.node_id) {
                node.inputs.insert(m.key.clone(), Value::String(pick));
            }
            continue;
        }
        let pick = prefer
            .iter()
            .find(|p| {
                m.options.contains(p)
                    && (family == crate::capabilities::ModelFamily::Unknown
                        || crate::capabilities::model_family(p) == family)
            })
            .or_else(|| {
                m.options.iter().find(|o| {
                    family != crate::capabilities::ModelFamily::Unknown
                        && crate::capabilities::model_family(o) == family
                })
            })
            .or_else(|| {
                // Text encoders and VAEs rarely carry a family in their names; a lone
                // file in that folder is the one to use.
                (family == crate::capabilities::ModelFamily::Unknown && m.options.len() == 1)
                    .then(|| &m.options[0])
            })
            .cloned();
        match pick {
            Some(p) => {
                if let Some(node) = prompt.get_mut(&m.node_id) {
                    node.inputs.insert(m.key.clone(), Value::String(p));
                }
            }
            None => left.push(m),
        }
    }
    left
}

/// A variation graph built from the graph that made a picture: its own loaders,
/// prompt and sampler, with the empty latent swapped for the picture, encoded by the
/// same VAE that decodes it. `None` when the graph has no empty latent to swap.
pub fn variation_from(prompt: &Prompt, denoise: f64) -> Option<Prompt> {
    if let Some(next) = h3_variation_from(prompt) {
        return Some(next);
    }
    let is_empty_latent = |class: &str| {
        let lc = class.to_ascii_lowercase();
        lc.starts_with("empty") && lc.contains("latent")
    };
    let (sampler_id, latent_id) = prompt.iter().find_map(|(id, n)| {
        let (src, _) = as_link(n.inputs.get("latent_image")?, prompt)?;
        is_empty_latent(&prompt[&src].class_type).then(|| (id.clone(), src))
    })?;
    let vae = prompt
        .values()
        .find(|n| n.class_type == "VAEDecode" || n.class_type == "VAEDecodeTiled")
        .and_then(|n| n.inputs.get("vae"))
        .filter(|v| as_link(v, prompt).is_some())?
        .clone();
    let mut next = prompt.clone();
    let top = prompt
        .keys()
        .filter_map(|k| k.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let (load, encode) = ((top + 1).to_string(), (top + 2).to_string());
    next.insert(
        load.clone(),
        PromptNode {
            class_type: "LoadImage".into(),
            inputs: BTreeMap::from([("image".into(), json!("source.png"))]),
            _meta: Some(PromptMeta {
                title: Some("Source image".into()),
            }),
        },
    );
    next.insert(
        encode.clone(),
        PromptNode {
            class_type: "VAEEncode".into(),
            inputs: BTreeMap::from([("pixels".into(), json!([load, 0])), ("vae".into(), vae)]),
            _meta: Some(PromptMeta {
                title: Some("Encode source".into()),
            }),
        },
    );
    if let Some(sampler) = next.get_mut(&sampler_id) {
        sampler
            .inputs
            .insert("latent_image".into(), json!([encode, 0]));
        if sampler.inputs.contains_key("denoise") {
            sampler.inputs.insert("denoise".into(), json!(denoise));
        }
    }
    // Custom samplers take their strength from the scheduler node.
    for node in next.values_mut() {
        if node.class_type == "BasicScheduler" && node.inputs.contains_key("denoise") {
            node.inputs.insert("denoise".into(), json!(denoise));
        }
    }
    let still_used = next.iter().any(|(id, n)| {
        id != &latent_id
            && n.inputs
                .values()
                .any(|v| as_link(v, prompt).is_some_and(|(src, _)| src == latent_id))
    });
    if !still_used {
        next.remove(&latent_id);
    }
    Some(next)
}

/// MiniMax H3-Image makes its own latent, so there's no empty latent to swap. Its
/// edit path is the variation: the take goes in as the first reference picture at its
/// own size, and the same prompt runs on it again.
fn h3_variation_from(prompt: &Prompt) -> Option<Prompt> {
    let cond = prompt.iter().find_map(|(id, n)| {
        (n.class_type == "MiniMaxH3ImageConditioning"
            && !n.inputs.keys().any(|k| k.starts_with("images.")))
        .then(|| id.clone())
    })?;
    let mut next = prompt.clone();
    let top = prompt
        .keys()
        .filter_map(|k| k.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let (load, size) = ((top + 1).to_string(), (top + 2).to_string());
    next.insert(
        load.clone(),
        PromptNode {
            class_type: "LoadImage".into(),
            inputs: BTreeMap::from([("image".into(), json!("source.png"))]),
            _meta: Some(PromptMeta {
                title: Some("Source image".into()),
            }),
        },
    );
    next.insert(
        size.clone(),
        PromptNode {
            class_type: "GetImageSize".into(),
            inputs: BTreeMap::from([("image".into(), json!([load, 0]))]),
            _meta: None,
        },
    );
    let node = next.get_mut(&cond)?;
    node.inputs.insert("images.image_1".into(), json!([load, 0]));
    node.inputs.insert("width".into(), json!([size, 0]));
    node.inputs.insert("height".into(), json!([size, 1]));
    Some(next)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_split_prompt_is_found_by_its_two_titles() {
        let wf = split_prompt_example("split", "by mel, masterpiece", "1girl, solo, standing");
        let split = split_prompt(&wf.prompt).expect("pair");
        assert_eq!(split.style, "by mel, masterpiece");
        assert_eq!(split.yours, "1girl, solo, standing");
        assert_eq!((split.style_node.as_str(), split.your_node.as_str()), ("8", "9"));
        // The one-field helpers point at the person's part, never the style.
        assert_eq!(prompt_text(&wf.prompt), "1girl, solo, standing");
        assert_eq!(primary_prompt_target(&wf.prompt).unwrap().0, "9");
        let controls = controls_for(&wf.prompt, &NodeDefinitions::new());
        let label = |id: &str| controls.iter().find(|c| c.node_id == id).unwrap().label.clone();
        assert_eq!(label("8"), "Style");
        assert_eq!(label("9"), "Prompt");
        // Negative stays where it was.
        assert_eq!(negative_prompt_text(&wf.prompt).unwrap().0, "3");
    }

    #[test]
    fn a_workflow_without_the_pair_keeps_the_one_field_prompt() {
        let plain = starter_workflow();
        assert!(split_prompt(&plain.prompt).is_none());
        assert_eq!(primary_prompt_target(&plain.prompt).unwrap().0, "2");
        let mut p = plain.prompt.clone();
        assert!(!fill_split_prompt(&mut p, Some("x"), Some("y")));
        assert_eq!(p, plain.prompt);
        // Only one of the two titles is not a pair either.
        let mut half = split_prompt_example("half", "style", "yours").prompt;
        half.get_mut("8").unwrap()._meta = None;
        assert!(split_prompt(&half).is_none());
        // Nor are two nodes with the same title.
        let mut twice = split_prompt_example("twice", "style", "yours").prompt;
        twice.get_mut("8").unwrap()._meta.as_mut().unwrap().title = Some("Your prompt".into());
        assert!(split_prompt(&twice).is_none());
    }

    #[test]
    fn filling_a_split_prompt_sets_only_the_two_values() {
        let wf = split_prompt_example("split", "style a", "yours a");
        let mut p = wf.prompt.clone();
        assert!(fill_split_prompt(&mut p, None, Some("Rukia, kimono, sitting")));
        let split = split_prompt(&p).unwrap();
        assert_eq!((split.style.as_str(), split.yours.as_str()), ("style a", "Rukia, kimono, sitting"));
        assert!(fill_split_prompt(&mut p, Some("by moss, by diives"), None));
        assert_eq!(split_prompt(&p).unwrap().style, "by moss, by diives");
        // The app never joins them: the join node and encoder keep their links.
        assert_eq!(p["10"].inputs, wf.prompt["10"].inputs);
        assert_eq!(p["2"].inputs, wf.prompt["2"].inputs);
    }

    #[test]
    fn an_imported_editor_graph_keeps_the_pair_titles() {
        let ui = json!({
            "nodes": [
                { "id": 8, "type": "PrimitiveStringMultiline", "title": "Style prompt", "inputs": [], "outputs": [{ "name": "STRING", "type": "STRING", "links": [1] }], "widgets_values": ["by mel"] },
                { "id": 9, "type": "PrimitiveStringMultiline", "title": "Your prompt", "inputs": [], "outputs": [{ "name": "STRING", "type": "STRING", "links": [2] }], "widgets_values": ["1girl, solo"] },
                { "id": 10, "type": "StringConcatenate", "inputs": [
                    { "name": "string_a", "type": "STRING", "link": 1 },
                    { "name": "string_b", "type": "STRING", "link": 2 }
                ], "outputs": [{ "name": "STRING", "type": "STRING", "links": [] }], "widgets_values": [", "] }
            ],
            "links": [[1, 8, 0, 10, 0, "STRING"], [2, 9, 0, 10, 1, "STRING"]]
        });
        let mut defs = NodeDefinitions::new();
        let def = |input: Value| -> crate::types::NodeDefinition {
            serde_json::from_value(json!({ "input": input })).unwrap()
        };
        defs.insert("PrimitiveStringMultiline".into(), def(json!({ "required": { "value": ["STRING", { "multiline": true }] } })));
        defs.insert("StringConcatenate".into(), def(json!({ "required": {
            "string_a": ["STRING", {}], "string_b": ["STRING", {}], "delimiter": ["STRING", {}]
        } })));
        let (prompt, _) = ui_to_prompt(&ui, &defs).expect("editor graph converts");
        let split = split_prompt(&prompt).expect("pair survives import");
        assert_eq!((split.style.as_str(), split.yours.as_str()), ("by mel", "1girl, solo"));
    }

    #[test]
    fn a_variation_reuses_the_graph_that_made_the_picture() {
        let w = anime_lora_workflow();
        let v = variation_from(&w.prompt, 0.55).expect("swappable");
        assert!(!v.contains_key("4"), "the empty latent goes");
        let (load, enc) = ("9", "10");
        assert_eq!(v[load].class_type, "LoadImage");
        assert_eq!(v[enc].inputs["vae"], json!(["1", 2]));
        assert_eq!(v["5"].inputs["latent_image"], json!([enc, 0]));
        assert_eq!(v["5"].inputs["denoise"], json!(0.55));
        assert_eq!(v["5"].inputs["model"], json!(["8", 0]), "keeps its own model");
        let caps = crate::capabilities::classify(&v);
        assert_eq!(caps.actions, vec![ActionKind::Vary]);
        assert!(variation_from(&v, 0.5).is_none(), "already a variation");
    }

    #[test]
    fn an_h3_picture_varies_through_its_edit_path() {
        let w = starter_workflows()
            .into_iter()
            .find(|w| w.id == "starter-h3-create")
            .unwrap();
        let v = variation_from(&w.prompt, 0.55).expect("h3 varies");
        let cond = &v["5"].inputs;
        assert_eq!(cond["images.image_1"], json!(["10", 0]));
        assert_eq!(v["10"].class_type, "LoadImage");
        assert_eq!(cond["width"], json!(["11", 0]));
        assert_eq!(cond["prompt"], w.prompt["5"].inputs["prompt"], "same prompt");
        assert_eq!(v["7"].inputs["latent_image"], json!(["5", 1]), "its own latent");
        let caps = crate::capabilities::classify(&v);
        assert!(caps.actions.contains(&ActionKind::Edit));
        assert!(variation_from(&v, 0.5).is_none(), "already a variation");
    }

    #[test]
    fn missing_models_are_swapped_only_for_the_same_family() {
        let mut defs = NodeDefinitions::new();
        let def = |opts: Value| NodeDefinition {
            input: crate::types::NodeInputsSpec {
                required: BTreeMap::from([("ckpt_name".into(), json!([opts]))]),
                optional: BTreeMap::new(),
            },
            ..Default::default()
        };
        defs.insert(
            "CheckpointLoaderSimple".into(),
            def(json!(["juggernautXL_v9.safetensors", "flux1-dev.safetensors"])),
        );
        let mut p: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "sd_xl_base_1.0.safetensors"}}
        }))
        .unwrap();
        assert_eq!(missing_models(&p, &defs).len(), 1);
        assert!(adopt_server_models(&mut p, &defs, &[]).is_empty());
        assert_eq!(p["1"].inputs["ckpt_name"], json!("juggernautXL_v9.safetensors"));

        defs.insert("CheckpointLoaderSimple".into(), def(json!([])));
        let mut p: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "sd_xl_base_1.0.safetensors"}}
        }))
        .unwrap();
        let left = adopt_server_models(&mut p, &defs, &[]);
        assert_eq!(left.len(), 1);
        assert!(left[0].options.is_empty());
    }

    #[test]
    fn any_upscale_model_on_the_server_will_do() {
        let upscalers = |opts: Value| {
            let mut defs = NodeDefinitions::new();
            defs.insert(
                "UpscaleModelLoader".into(),
                NodeDefinition {
                    input: crate::types::NodeInputsSpec {
                        required: BTreeMap::from([("model_name".into(), json!([opts]))]),
                        optional: BTreeMap::new(),
                    },
                    ..Default::default()
                },
            );
            defs
        };
        let anime = || -> Prompt {
            serde_json::from_value(json!({
                "1": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}}
            }))
            .unwrap()
        };
        // An anime model stays anime, even under a name no rule knows.
        let mut p = anime();
        let defs = upscalers(json!(["RealESRGAN_x4plus.pth", "my_anime_upscaler.pth"]));
        assert!(adopt_server_models(&mut p, &defs, &[]).is_empty());
        assert_eq!(p["1"].inputs["model_name"], json!("my_anime_upscaler.pth"));
        // Otherwise the first file in upscale_models is used.
        let mut p = anime();
        let defs = upscalers(json!(["nmkd-superscale.pth", "BSRGAN.pth"]));
        assert!(adopt_server_models(&mut p, &defs, &[]).is_empty());
        assert_eq!(p["1"].inputs["model_name"], json!("nmkd-superscale.pth"));
    }

    #[test]
    fn anime_pictures_upscale_with_esrgan_and_photos_with_seedvr2() {
        let starter = |id: &str| {
            starter_workflows()
                .into_iter()
                .find(|w| w.id == id)
                .unwrap()
                .prompt
        };
        assert_eq!(looks_anime(&starter("starter-anima-dit")), Some(true));
        assert_eq!(looks_anime(&starter("starter-h3-create")), Some(false));
        let mut h3 = starter("starter-h3-create");
        let (id, key, _) = primary_prompt_target(&h3).unwrap();
        h3.get_mut(&id)
            .unwrap()
            .inputs
            .insert(key, json!("1girl, cel shading, rooftop at night"));
        assert_eq!(looks_anime(&h3), Some(true), "an anime prompt on H3");
        let order = |anime| {
            let mut ids = [
                "starter-seedvr2-upscale",
                "starter-upscale-refine",
                "starter-upscale",
            ];
            ids.sort_by_key(|id| upscale_preference(id, anime));
            ids
        };
        assert_eq!(
            order(Some(true)),
            ["starter-upscale", "starter-upscale-refine", "starter-seedvr2-upscale"]
        );
        assert_eq!(order(Some(false))[0], "starter-seedvr2-upscale");
        assert_eq!(order(None)[0], "starter-upscale");
    }

    use super::*;

    #[test]
    fn controls_classify_prompts_sampling_and_bypass_lora() {
        let wf = anime_lora_workflow();
        let controls = controls_for(&wf.prompt, &NodeDefinitions::new());
        assert!(
            controls
                .iter()
                .any(|c| c.label == "Prompt" && c.group == ControlGroup::Prompt)
        );
        assert!(
            controls
                .iter()
                .any(|c| c.label == "Negative prompt" && c.group == ControlGroup::Prompt)
        );
        assert!(
            controls
                .iter()
                .any(|c| c.key == "steps" && c.group == ControlGroup::Sampling)
        );

        let mut defs = NodeDefinitions::new();
        defs.insert(
            "LoraLoader".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into(), "CLIP".into()]),
                input: crate::types::NodeInputsSpec {
                    required: BTreeMap::from([
                        ("model".into(), json!(["MODEL"])),
                        ("clip".into(), json!(["CLIP"])),
                        (
                            "lora_name".into(),
                            json!([["a.safetensors", "b.safetensors"]]),
                        ),
                    ]),
                    optional: BTreeMap::new(),
                },
                ..Default::default()
            },
        );
        let bypassed = bypass_nodes(&wf.prompt, &["8".into()], &defs).unwrap();
        assert!(!bypassed.contains_key("8"));
        assert_eq!(bypassed["5"].inputs["model"], json!(["1", 0]));
        assert_eq!(bypassed["2"].inputs["clip"], json!(["1", 1]));

        let (with_second, new_id) = add_lora(&wf.prompt, &defs, "b.safetensors").unwrap();
        assert!(with_second.contains_key(&new_id));
        let removed = remove_lora(&with_second, &new_id, &defs).unwrap();
        assert!(!removed.contains_key(&new_id));
    }

    #[test]
    fn temporary_runs_reject_mixed_outputs_and_game_inputs() {
        let defs = NodeDefinitions::default();
        let mut prompt = starter_workflow().prompt;
        let preview = temporary_prompt(prompt.clone(), &defs).unwrap();
        assert_eq!(preview["7"].class_type, "PreviewImage");
        assert!(!preview["7"].inputs.contains_key("filename_prefix"));
        for class in ["SaveVideo", "SukiWriter", "MadoKrea2EditControl", "CustomProcessor"] {
            let mut extra = prompt["7"].clone();
            extra.class_type = class.into();
            prompt.insert("extra".into(), extra);
            assert!(temporary_prompt(prompt.clone(), &defs).is_err());
        }
        for path in ["mado_cache_guide.png", "SUKI/guide.png"] {
            let extra = prompt.get_mut("extra").unwrap();
            extra.class_type = "LoadImage".into();
            extra.inputs.insert("image".into(), json!(path));
            assert!(temporary_prompt(prompt.clone(), &defs).is_err());
        }
    }

    #[test]
    fn output_mode_rewrites_only_target_nodes() {
        let wf = starter_workflow();
        let preview = apply_output_mode(&wf.prompt, OutputMode::Preview, &wf.name);
        assert_eq!(preview["7"].class_type, "PreviewImage");
        assert!(!preview["7"].inputs.contains_key("filename_prefix"));
        let saved = apply_output_mode(&preview, OutputMode::Save, "My Study");
        assert_eq!(saved["7"].class_type, "SaveImage");
        assert_eq!(
            saved["7"].inputs["filename_prefix"],
            json!("ComfyStudio/My_Study")
        );
    }

    fn sdxl_definitions() -> NodeDefinitions {
        let mut defs = NodeDefinitions::new();
        // `order` mirrors ComfyUI's input_order so widget keys follow widgets_values.
        let spec = |required: &[(&str, Value)], order: &[&str]| NodeDefinition {
            input: crate::types::NodeInputsSpec {
                required: required
                    .iter()
                    .cloned()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
                optional: BTreeMap::new(),
            },
            input_order: Some(crate::types::NodeInputOrder {
                required: order.iter().map(|s| s.to_string()).collect(),
                optional: Vec::new(),
            }),
            ..Default::default()
        };
        defs.insert(
            "CheckpointLoaderSimple".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into(), "CLIP".into(), "VAE".into()]),
                ..spec(
                    &[(
                        "ckpt_name",
                        json!([["sd_xl_base_1.0.safetensors", "other.safetensors"]]),
                    )],
                    &["ckpt_name"],
                )
            },
        );
        defs.insert(
            "CLIPTextEncode".into(),
            spec(
                &[
                    ("text", json!(["STRING", { "multiline": true }])),
                    ("clip", json!(["CLIP"])),
                ],
                &["clip", "text"],
            ),
        );
        defs.insert(
            "EmptyLatentImage".into(),
            NodeDefinition {
                output: Some(vec!["LATENT".into()]),
                ..spec(
                    &[
                        ("width", json!(["INT", { "default": 512 }])),
                        ("height", json!(["INT", { "default": 512 }])),
                        ("batch_size", json!(["INT", { "default": 1 }])),
                    ],
                    &["width", "height", "batch_size"],
                )
            },
        );
        defs.insert(
            "KSampler".into(),
            NodeDefinition {
                output: Some(vec!["LATENT".into()]),
                ..spec(
                    &[
                        ("model", json!(["MODEL"])),
                        ("positive", json!(["CONDITIONING"])),
                        ("negative", json!(["CONDITIONING"])),
                        ("latent_image", json!(["LATENT"])),
                        ("seed", json!(["INT", { "default": 0 }])),
                        ("steps", json!(["INT", { "default": 20 }])),
                        ("cfg", json!(["FLOAT", { "default": 8.0 }])),
                        ("sampler_name", json!([["euler", "dpmpp_2m"]])),
                        ("scheduler", json!([["normal", "karras"]])),
                        ("denoise", json!(["FLOAT", { "default": 1.0 }])),
                    ],
                    &[
                        "model",
                        "positive",
                        "negative",
                        "latent_image",
                        "seed",
                        "steps",
                        "cfg",
                        "sampler_name",
                        "scheduler",
                        "denoise",
                    ],
                )
            },
        );
        defs.insert(
            "VAEDecode".into(),
            spec(
                &[("samples", json!(["LATENT"])), ("vae", json!(["VAE"]))],
                &["samples", "vae"],
            ),
        );
        defs.insert(
            "SaveImage".into(),
            spec(
                &[
                    ("images", json!(["IMAGE"])),
                    ("filename_prefix", json!(["STRING"])),
                ],
                &["images", "filename_prefix"],
            ),
        );
        defs.insert(
            "LoraLoader".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into(), "CLIP".into()]),
                ..spec(
                    &[
                        ("model", json!(["MODEL"])),
                        ("clip", json!(["CLIP"])),
                        ("lora_name", json!([["a.safetensors", "b.safetensors"]])),
                        ("strength_model", json!(["FLOAT", { "default": 1.0 }])),
                        ("strength_clip", json!(["FLOAT", { "default": 1.0 }])),
                    ],
                    &[
                        "model",
                        "clip",
                        "lora_name",
                        "strength_model",
                        "strength_clip",
                    ],
                )
            },
        );
        defs.insert(
            "LoraLoaderModelOnly".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into()]),
                ..spec(
                    &[
                        ("model", json!(["MODEL"])),
                        ("lora_name", json!([["a.safetensors", "b.safetensors"]])),
                        ("strength_model", json!(["FLOAT", { "default": 1.0 }])),
                    ],
                    &["model", "lora_name", "strength_model"],
                )
            },
        );
        defs
    }

    /// A minimal editor (UI) workflow matching the starter SDXL prompt.
    fn sdxl_editor_graph() -> Value {
        json!({
            "last_node_id": 7,
            "last_link_id": 6,
            "nodes": [
                { "id": 1, "type": "CheckpointLoaderSimple", "title": "Load Checkpoint",
                  "pos": [40, 40], "size": [315, 98], "order": 0, "mode": 0,
                  "outputs": [
                      { "name": "MODEL", "type": "MODEL", "links": [1], "slot_index": 0 },
                      { "name": "CLIP", "type": "CLIP", "links": [2, 3], "slot_index": 1 },
                      { "name": "VAE", "type": "VAE", "links": [4], "slot_index": 2 }
                  ],
                  "widgets_values": ["sd_xl_base_1.0.safetensors"] },
                { "id": 2, "type": "CLIPTextEncode", "title": "Positive Prompt",
                  "pos": [400, 40], "size": [315, 120], "order": 1, "mode": 0,
                  "inputs": [{ "name": "clip", "type": "CLIP", "link": 2 }],
                  "outputs": [{ "name": "CONDITIONING", "type": "CONDITIONING", "links": [5], "slot_index": 0 }],
                  "widgets_values": ["cinematic architectural courtyard at dusk, warm lantern light, rain reflections on slate stone, 35mm film"] },
                { "id": 3, "type": "CLIPTextEncode", "title": "Negative Prompt",
                  "pos": [400, 200], "size": [315, 120], "order": 2, "mode": 0,
                  "inputs": [{ "name": "clip", "type": "CLIP", "link": 3 }],
                  "outputs": [{ "name": "CONDITIONING", "type": "CONDITIONING", "links": [6], "slot_index": 0 }],
                  "widgets_values": ["blurry, watermark, oversaturated, deformed"] },
                { "id": 4, "type": "EmptyLatentImage", "title": "Empty Latent",
                  "pos": [40, 300], "size": [315, 110], "order": 3, "mode": 0,
                  "outputs": [{ "name": "LATENT", "type": "LATENT", "links": [7], "slot_index": 0 }],
                  "widgets_values": [1024, 1024, 1] },
                { "id": 5, "type": "KSampler", "title": "KSampler",
                  "pos": [760, 40], "size": [315, 262], "order": 4, "mode": 0,
                  "inputs": [
                      { "name": "model", "type": "MODEL", "link": 1 },
                      { "name": "positive", "type": "CONDITIONING", "link": 5 },
                      { "name": "negative", "type": "CONDITIONING", "link": 6 },
                      { "name": "latent_image", "type": "LATENT", "link": 7 }
                  ],
                  "outputs": [{ "name": "LATENT", "type": "LATENT", "links": [8], "slot_index": 0 }],
                  "widgets_values": [420819, "randomize", 28, 6.5, "dpmpp_2m", "karras", 1.0] },
                { "id": 6, "type": "VAEDecode", "title": "VAE Decode",
                  "pos": [1100, 40], "size": [315, 82], "order": 5, "mode": 0,
                  "inputs": [
                      { "name": "samples", "type": "LATENT", "link": 8 },
                      { "name": "vae", "type": "VAE", "link": 4 }
                  ],
                  "outputs": [{ "name": "IMAGE", "type": "IMAGE", "links": [9], "slot_index": 0 }] },
                { "id": 7, "type": "SaveImage", "title": "Save Image",
                  "pos": [1450, 40], "size": [315, 98], "order": 6, "mode": 0,
                  "inputs": [{ "name": "images", "type": "IMAGE", "link": 9 }],
                  "widgets_values": ["ComfyStudio"] }
            ],
            "links": [
                [1, 1, 0, 5, 0, "MODEL"],
                [2, 1, 1, 2, 0, "CLIP"],
                [3, 1, 1, 3, 0, "CLIP"],
                [4, 1, 2, 6, 1, "VAE"],
                [5, 2, 0, 5, 1, "CONDITIONING"],
                [6, 3, 0, 5, 2, "CONDITIONING"],
                [7, 4, 0, 5, 3, "LATENT"],
                [8, 5, 0, 6, 0, "LATENT"],
                [9, 6, 0, 7, 0, "IMAGE"]
            ]
        })
    }

    #[test]
    fn patch_editor_graph_writes_widget_values_and_verifies() {
        let defs = sdxl_definitions();
        let graph = sdxl_editor_graph();
        let wf = starter_workflow();
        // Round-trip sanity: the editor graph converts back to the starter prompt.
        let (converted, issues) = ui_to_prompt(&graph, &defs).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(converted, wf.prompt);

        let edited = with_input(&wf.prompt, "5", "steps", json!(40));
        let patched = patch_editor_graph(&graph, &edited, &defs);
        assert!(patched.verified);
        let ksampler = patched.graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!(5))
            .unwrap();
        assert_eq!(ksampler["widgets_values"][2], json!(40));
    }

    #[test]
    fn patch_editor_graph_mirrors_added_and_removed_loras() {
        let defs = sdxl_definitions();
        let graph = sdxl_editor_graph();
        let wf = starter_workflow();

        let (with_lora, lora_id) = add_lora(&wf.prompt, &defs, "a.safetensors").unwrap();
        let patched = patch_editor_graph(&graph, &with_lora, &defs);
        assert!(patched.verified);
        let nodes = patched.graph["nodes"].as_array().unwrap();
        let lora_node = nodes
            .iter()
            .find(|n| n["id"] == json!(lora_id.parse::<u64>().unwrap()))
            .expect("added LoRA node mirrored into the graph");
        assert_eq!(lora_node["type"], json!("LoraLoader"));
        // Sampler model input now reads from the LoRA.
        let links = patched.graph["links"].as_array().unwrap();
        let model_link = links
            .iter()
            .find(|l| l[3] == json!(5) && l[4] == json!(0))
            .unwrap();
        assert_eq!(model_link[1], json!(lora_id.parse::<u64>().unwrap()));

        // Removing it again restores the original wiring.
        let removed = remove_lora(&with_lora, &lora_id, &defs).unwrap();
        let restored = patch_editor_graph(&patched.graph, &removed, &defs);
        assert!(restored.verified);
        assert!(
            !restored.graph["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["type"] == json!("LoraLoader"))
        );
    }

    #[test]
    fn patch_editor_graph_updates_primitive_driven_widgets() {
        let defs = sdxl_definitions();
        let mut graph = sdxl_editor_graph();
        // Rewire KSampler steps through a PrimitiveNode.
        let nodes = graph["nodes"].as_array_mut().unwrap();
        let sampler = nodes.iter_mut().find(|n| n["id"] == json!(5)).unwrap();
        let inputs = sampler["inputs"].as_array_mut().unwrap();
        for (name, ty) in [
            ("seed", "INT"),
            ("steps", "INT"),
            ("cfg", "FLOAT"),
            ("sampler_name", "COMBO"),
            ("scheduler", "COMBO"),
            ("denoise", "FLOAT"),
        ] {
            inputs.push(json!({
                "name": name, "type": ty,
                "link": if name == "steps" { json!(100) } else { Value::Null },
                "widget": { "name": name }
            }));
        }
        nodes.push(json!({
            "id": 8, "type": "PrimitiveNode", "title": "Steps",
            "pos": [760, 340], "size": [200, 82], "order": 7, "mode": 0,
            "outputs": [{ "name": "INT", "type": "INT", "links": [100], "slot_index": 0 }],
            "widgets_values": [28]
        }));
        graph["links"]
            .as_array_mut()
            .unwrap()
            .push(json!([100, 8, 0, 5, 4, "INT"]));
        graph["last_node_id"] = json!(8);
        graph["last_link_id"] = json!(100);

        let wf = starter_workflow();
        let (converted, issues) = ui_to_prompt(&graph, &defs).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(converted, wf.prompt);

        let edited = with_input(&wf.prompt, "5", "steps", json!(50));
        let patched = patch_editor_graph(&graph, &edited, &defs);
        assert!(patched.verified);
        let primitive = patched.graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!(8))
            .unwrap();
        assert_eq!(primitive["widgets_values"][0], json!(50));
    }

    #[test]
    fn patch_editor_graph_rejects_non_editor_and_structural_mismatch() {
        let defs = sdxl_definitions();
        let graph = sdxl_editor_graph();
        let wf = starter_workflow();

        // API-format input is not an editor graph.
        let api = serde_json::to_value(&wf.prompt).unwrap();
        assert!(!patch_editor_graph(&api, &wf.prompt, &defs).verified);

        // A dropped non-LoRA node cannot be mirrored.
        let mut missing_node = wf.prompt.clone();
        missing_node.remove("4");
        missing_node
            .get_mut("5")
            .unwrap()
            .inputs
            .remove("latent_image");
        let patched = patch_editor_graph(&graph, &missing_node, &defs);
        assert!(!patched.verified);
    }

    #[test]
    fn controls_order_prompt_then_model_size_sampling() {
        let wf = starter_workflow();
        let defs = sdxl_definitions();
        let controls = controls_for(&wf.prompt, &defs);
        let order: Vec<(&str, &str)> = controls
            .iter()
            .map(|c| (c.key.as_str(), c.label.as_str()))
            .collect();

        let pos = |key: &str, label: Option<&str>| {
            controls
                .iter()
                .position(|c| c.key == key && label.is_none_or(|l| c.label == l))
                .unwrap_or(usize::MAX)
        };
        // Prompt group leads.
        assert_eq!(pos("text", Some("Prompt")), 0);
        assert_eq!(pos("text", Some("Negative prompt")), 1);
        // Model names before sizes before sampling.
        assert!(pos("ckpt_name", None) < pos("width", None));
        assert!(pos("width", None) < pos("height", None));
        assert!(pos("height", None) < pos("batch_size", None));
        assert!(pos("batch_size", None) < pos("steps", None));
        assert!(pos("steps", None) < pos("cfg", None));
        assert!(pos("cfg", None) < pos("sampler_name", None));
        assert!(pos("sampler_name", None) < pos("scheduler", None));
        assert!(pos("scheduler", None) < pos("seed", None));
        assert!(pos("seed", None) < pos("denoise", None));
        let _ = order;
    }

    #[test]
    fn controls_classify_known_combo_keys_as_select_offline() {
        let wf = starter_workflow();
        let controls = controls_for(&wf.prompt, &NodeDefinitions::new());
        let sampler = controls.iter().find(|c| c.key == "sampler_name").unwrap();
        assert_eq!(sampler.kind, ControlKind::Select);
        assert!(sampler.options.is_empty());
        let ckpt = controls.iter().find(|c| c.key == "ckpt_name").unwrap();
        assert_eq!(ckpt.kind, ControlKind::Select);
        let scheduler = controls.iter().find(|c| c.key == "scheduler").unwrap();
        assert_eq!(scheduler.kind, ControlKind::Select);
        // Non-combo keys still classify normally.
        let steps = controls.iter().find(|c| c.key == "steps").unwrap();
        assert_eq!(steps.kind, ControlKind::Number);
    }

    #[test]
    fn has_image_input_detects_loadimage_nodes() {
        let wf = starter_workflow();
        assert!(!has_image_input(&wf.prompt));
        let mut prompt = wf.prompt.clone();
        prompt.insert(
            "9".into(),
            PromptNode {
                class_type: "LoadImage".into(),
                inputs: BTreeMap::from([("image".into(), json!("ref.png"))]),
                _meta: None,
            },
        );
        assert!(has_image_input(&prompt));
    }

    #[test]
    fn patch_editor_graph_initializes_null_output_links_array() {
        let defs = sdxl_definitions();
        let mut graph = sdxl_editor_graph();
        if let Some(nodes) = graph.get_mut("nodes").and_then(Value::as_array_mut) {
            if let Some(ckpt) = nodes.iter_mut().find(|n| n.get("id") == Some(&json!(1))) {
                if let Some(outs) = ckpt.get_mut("outputs").and_then(Value::as_array_mut) {
                    for out in outs.iter_mut().take(2) {
                        if let Some(obj) = out.as_object_mut() {
                            obj.insert("links".into(), Value::Null);
                        }
                    }
                }
            }
        }
        let wf = starter_workflow();
        let (with_lora, _) = add_lora(&wf.prompt, &defs, "a.safetensors").unwrap();
        let patched = patch_editor_graph(&graph, &with_lora, &defs);
        assert!(patched.verified);
        let ckpt = patched.graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!(1))
            .unwrap();
        let outs = ckpt["outputs"].as_array().unwrap();
        assert!(outs[0]["links"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(outs[1]["links"].as_array().is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn prompt_text_handles_cfg_guider_and_primitive_string_multiline() {
        let mut prompt = Prompt::new();
        prompt.insert(
            "1".into(),
            PromptNode {
                class_type: "PrimitiveStringMultiline".into(),
                inputs: BTreeMap::from([("value".into(), json!("cinematic harbor at dusk"))]),
                _meta: None,
            },
        );
        prompt.insert(
            "2".into(),
            PromptNode {
                class_type: "CLIPTextEncode".into(),
                inputs: BTreeMap::from([("text".into(), json!(["1", 0]))]),
                _meta: None,
            },
        );
        prompt.insert(
            "3".into(),
            PromptNode {
                class_type: "CLIPTextEncode".into(),
                inputs: BTreeMap::from([("text".into(), json!("blurry, watermark"))]),
                _meta: None,
            },
        );
        prompt.insert(
            "4".into(),
            PromptNode {
                class_type: "CFGGuider".into(),
                inputs: BTreeMap::from([
                    ("positive".into(), json!(["2", 0])),
                    ("negative".into(), json!(["3", 0])),
                ]),
                _meta: None,
            },
        );
        assert_eq!(prompt_text(&prompt), "cinematic harbor at dusk");
        assert_eq!(
            primary_prompt_target(&prompt),
            Some((
                "1".into(),
                "value".into(),
                "cinematic harbor at dusk".into()
            ))
        );
        assert_eq!(
            negative_prompt_text(&prompt),
            Some(("3".into(), "text".into(), "blurry, watermark".into()))
        );
    }

    #[test]
    fn prompt_text_handles_basic_guider_and_flux_encoder() {
        let mut prompt = Prompt::new();
        prompt.insert(
            "1".into(),
            PromptNode {
                class_type: "CLIPTextEncodeFlux".into(),
                inputs: BTreeMap::from([
                    ("clip_l".into(), json!("neon alley")),
                    ("t5xxl".into(), json!("rainy neon alley in Tokyo")),
                ]),
                _meta: None,
            },
        );
        prompt.insert(
            "2".into(),
            PromptNode {
                class_type: "BasicGuider".into(),
                inputs: BTreeMap::from([("conditioning".into(), json!(["1", 0]))]),
                _meta: None,
            },
        );
        assert!(!prompt_text(&prompt).is_empty());
        assert!(primary_prompt_target(&prompt).is_some());
    }
}
pub use crate::capabilities::*;
