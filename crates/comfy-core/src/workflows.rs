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
            .ok_or_else(|| "Every node in an API workflow must have an inputs object.".to_string())?;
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
        out.insert(id.clone(), PromptNode { class_type, inputs, _meta });
    }
    Ok(out)
}

#[derive(Clone, Debug)]
struct DeclaredInput {
    kind: Value,
    options: serde_json::Map<String, Value>,
}

fn declared_inputs(def: Option<&NodeDefinition>) -> Vec<(String, DeclaredInput)> {
    let Some(def) = def else {
        return Vec::new();
    };
    let mut combined: BTreeMap<String, Value> = BTreeMap::new();
    for (k, v) in &def.input.required {
        combined.insert(k.clone(), v.clone());
    }
    for (k, v) in &def.input.optional {
        combined.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let mut ordered_keys: Vec<String> = Vec::new();
    if let Some(order) = &def.input_order {
        for key in order.required.iter().chain(order.optional.iter()) {
            if combined.contains_key(key) && !ordered_keys.contains(key) {
                ordered_keys.push(key.clone());
            }
        }
    }
    for key in combined.keys() {
        if !ordered_keys.contains(key) {
            ordered_keys.push(key.clone());
        }
    }
    ordered_keys
        .into_iter()
        .filter_map(|key| {
            let spec = combined.remove(&key)?;
            let arr = spec.as_array()?;
            let raw_type = arr.first()?.clone();
            let opts = arr
                .get(1)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let kind = if raw_type.as_str() == Some("COMBO") {
                opts.get("options").cloned().unwrap_or(raw_type)
            } else {
                raw_type
            };
            Some((key, DeclaredInput { kind, options: opts }))
        })
        .collect()
}

fn widget_keys_for_ui_node(node: &serde_json::Map<String, Value>, definitions: &NodeDefinitions) -> Vec<String> {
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
            let force_input = decl.options.get("forceInput").and_then(Value::as_bool).unwrap_or(false);
            let widgetable = decl.kind.is_array()
                || matches!(decl.kind.as_str(), Some("INT" | "FLOAT" | "STRING" | "BOOLEAN"));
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

pub fn ui_to_prompt(graph: &Value, definitions: &NodeDefinitions) -> Result<(Prompt, Vec<String>), String> {
    let root = graph.as_object().ok_or("Editor workflow must be an object.")?;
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
        let obj = raw.as_object().ok_or("Malformed node in editor workflow.")?;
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
        let node = raw.as_object().unwrap();
        let id = id_str(node.get("id").unwrap()).unwrap();
        let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
        let mode = node.get("mode").and_then(Value::as_i64).unwrap_or(0);
        if UI_ONLY.contains(&node_type) || mode == 2 {
            continue;
        }
        if mode == 4 {
            let title = node.get("title").and_then(Value::as_str).unwrap_or(node_type);
            issues.push(format!("{title} #{id}: bypassed nodes need API-format export."));
            continue;
        }
        if is_uuid_subgraph(node_type) {
            let title = node.get("title").and_then(Value::as_str).unwrap_or("Subgraph");
            issues.push(format!("{title} #{id}: export API format to flatten this subgraph safely."));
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

fn text_sources(prompt: &Prompt, sampler_input: &str) -> HashSet<String> {
    let mut results = HashSet::new();
    let mut pending = Vec::new();
    for node in prompt.values() {
        if node.class_type.to_ascii_lowercase().contains("sampler") {
            if let Some(val) = node.inputs.get(sampler_input) {
                if let Some((src_id, _)) = as_link(val, prompt) {
                    pending.push(src_id);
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
        if node.inputs.get("text").is_some_and(Value::is_string)
            || node.inputs.get("prompt").is_some_and(Value::is_string)
        {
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

pub fn controls_for(prompt: &Prompt, definitions: &NodeDefinitions) -> Vec<Control> {
    let positives = text_sources(prompt, "positive");
    let negatives = text_sources(prompt, "negative");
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
        let declared: HashMap<String, DeclaredInput> =
            declared_inputs(def).into_iter().collect();

        for (key, value) in &node.inputs {
            if as_link(value, prompt).is_some() {
                continue;
            }
            let decl = declared.get(key);
            let choices = decl
                .and_then(|d| d.kind.as_array())
                .cloned()
                .unwrap_or_default();
            let mut kind = if !choices.is_empty() {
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
            } else if matches!(key.as_str(), "text" | "prompt" | "positive" | "negative")
                && value.is_string()
            {
                group = ControlGroup::Prompt;
                label = if negatives.contains(id) {
                    "Negative prompt".into()
                } else if positives.contains(id) {
                    "Prompt".into()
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
                min: decl.and_then(|d| d.options.get("min")).and_then(Value::as_f64),
                max: decl.and_then(|d| d.options.get("max")).and_then(Value::as_f64),
                step: decl.and_then(|d| d.options.get("step")).and_then(Value::as_f64),
            });
        }
    }

    controls.sort_by_key(|c| usize::from(c.label == "Negative prompt"));
    controls
}

pub fn prompt_text(prompt: &Prompt) -> String {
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
        || declared_inputs(definitions.get(class_type))
            .iter()
            .any(|(k, _)| k == "lora_name")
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
        .ok_or_else(|| "No sampler takes a model here, so there is nowhere to add a LoRA.".to_string())?;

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
    if mode == OutputMode::Workflow {
        return prompt.clone();
    }
    let from = match mode {
        OutputMode::Save => "PreviewImage",
        OutputMode::Preview => "SaveImage",
        OutputMode::Workflow => unreachable!(),
    };
    if !prompt.values().any(|n| n.class_type == from) {
        return prompt.clone();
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
        if trimmed_wf.is_empty() { "Studio" } else { trimmed_wf }
    );

    let mut next = prompt.clone();
    for node in next.values_mut() {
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
    next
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
                matches!(arr.first()?.as_str()?, "execution_success" | "execution_error")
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

        for (node_id, output_val) in outputs {
            let Some(output_map) = output_val.as_object() else {
                continue;
            };
            for values in output_map.values() {
                let Some(arr) = values.as_array() else {
                    continue;
                };
                for item in arr {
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
                    let dimensions = obj
                        .get("metadata")
                        .and_then(Value::as_object)
                        .and_then(|meta| {
                            let w = meta.get("width")?.as_u64()? as u32;
                            let h = meta.get("height")?.as_u64()? as u32;
                            (w > 0 && h > 0).then_some(Dimensions { width: w, height: h })
                        });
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
                        media: MediaKind::from_filename(filename),
                        server: server.to_string(),
                        by_studio: studio_wf.is_some(),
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
            (48.0 + lvl as f32 * 320.0, 48.0 + row as f32 * 220.0, 276.0, computed_h)
        };

        positions.push(GraphNodePosition {
            id: id.clone(),
            x,
            y,
            width,
            height,
        });

        let declared: HashMap<String, DeclaredInput> =
            declared_inputs(def).into_iter().collect();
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
        name: "SDXL Studio".into(),
        source: WorkflowSource::Starter,
        prompt,
        original: None,
        issues: Vec::new(),
        pinned: vec!["5:steps".into(), "5:cfg".into(), "4:width".into(), "4:height".into()],
        bypassed: Vec::new(),
        updated: 0,
        server: None,
        server_file: None,
        server_revision: None,
        synced_hash: None,
        opens_in_app_mode: true,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_classify_prompts_sampling_and_bypass_lora() {
        let wf = anime_lora_workflow();
        let controls = controls_for(&wf.prompt, &NodeDefinitions::new());
        assert!(controls.iter().any(|c| c.label == "Prompt" && c.group == ControlGroup::Prompt));
        assert!(controls.iter().any(|c| c.label == "Negative prompt" && c.group == ControlGroup::Prompt));
        assert!(controls.iter().any(|c| c.key == "steps" && c.group == ControlGroup::Sampling));

        let mut defs = NodeDefinitions::new();
        defs.insert(
            "LoraLoader".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into(), "CLIP".into()]),
                input: crate::types::NodeInputsSpec {
                    required: BTreeMap::from([
                        ("model".into(), json!(["MODEL"])),
                        ("clip".into(), json!(["CLIP"])),
                        ("lora_name".into(), json!([["a.safetensors", "b.safetensors"]])),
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
    fn output_mode_rewrites_only_target_nodes() {
        let wf = starter_workflow();
        let preview = apply_output_mode(&wf.prompt, OutputMode::Preview, &wf.name);
        assert_eq!(preview["7"].class_type, "PreviewImage");
        assert!(!preview["7"].inputs.contains_key("filename_prefix"));
        let saved = apply_output_mode(&preview, OutputMode::Save, "My Study");
        assert_eq!(saved["7"].class_type, "SaveImage");
        assert_eq!(saved["7"].inputs["filename_prefix"], json!("ComfyStudio/My_Study"));
    }
}
