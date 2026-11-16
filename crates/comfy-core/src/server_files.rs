use crate::saved_state::{is_saved_state_signature, saved_state_signature};
use crate::types::{Prompt, Workflow, WorkflowSource};
use crate::workflows::{hash_workflow_state, validate_prompt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

pub const WORKFLOW_DIR: &str = "workflows";
pub const RECIPE_DIR: &str = "comfy-studio/recipes";
pub const BACKUP_DIR: &str = "comfy-studio/backups";

pub fn base_name(path: &str) -> String {
    let tail = path.rsplit('/').next().unwrap_or(path);
    if tail.len() >= 5 && tail[tail.len() - 5..].eq_ignore_ascii_case(".json") {
        tail[..tail.len() - 5].to_string()
    } else {
        tail.to_string()
    }
}

fn is_windows_reserved(stem: &str) -> bool {
    let head = stem.split('.').next().unwrap_or(stem).to_lowercase();
    matches!(
        head.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "com¹"
            | "com²"
            | "com³"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
            | "lpt¹"
            | "lpt²"
            | "lpt³"
    )
}

/// Safe cross-platform filename matching `src/serverFiles.ts`.
pub fn safe_name(value: &str) -> String {
    let normalized: String = value.nfc().collect();
    let filtered: String = normalized
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '(' | ')' | '-'))
        .collect();
    let mut collapsed = String::with_capacity(filtered.len());
    let mut prev_space = false;
    for ch in filtered.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    let mut stem = collapsed.trim_start_matches(['.', ' ']).to_string();
    if is_windows_reserved(&stem) {
        stem.insert(0, '_');
    }
    let mut bytes = 0usize;
    let mut cleaned = String::new();
    for ch in stem.chars().take(80) {
        bytes += ch.len_utf8();
        if bytes <= 200 {
            cleaned.push(ch);
        } else {
            break;
        }
    }
    let trimmed = cleaned.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "Untitled".into()
    } else {
        trimmed.to_string()
    }
}

pub fn backup_path(path: &str, stamp: &str) -> String {
    format!("{BACKUP_DIR}/{}-{stamp}.json", safe_name(&base_name(path)))
}

pub fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'(' | b')' | b'!' | b'*' | b'\'') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

pub fn userdata_route(path: &str, overwrite: Option<bool>) -> String {
    let encoded = percent_encode_component(path);
    match overwrite {
        Some(flag) => format!("/userdata/{encoded}?overwrite={flag}"),
        None => format!("/userdata/{encoded}"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecipeFile {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub saved: String,
    pub prompt: Prompt,
    #[serde(default)]
    pub pinned: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bypassed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
}

pub fn build_recipe_file(workflow: &Workflow, name: &str, saved_iso: String) -> RecipeFile {
    RecipeFile {
        format: "comfy-studio-recipe".into(),
        version: 1,
        name: name.to_string(),
        saved: saved_iso,
        prompt: workflow.prompt.clone(),
        pinned: workflow.pinned.clone(),
        bypassed: workflow.bypassed.clone(),
        based_on: workflow.server_file.clone(),
    }
}

pub fn workflow_from_recipe(raw: &Value, path: &str, server: &str) -> Option<Workflow> {
    let map = raw.as_object()?;
    if map.get("format")?.as_str()? != "comfy-studio-recipe" {
        return None;
    }
    if map.get("version")?.as_u64()? != 1 {
        return None;
    }
    let revision = saved_state_signature(raw).ok()?;
    let prompt = validate_prompt(map.get("prompt")?).ok()?;
    let name = map
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| base_name(path));
    let pinned = map
        .get("pinned")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut bypassed: Vec<String> = map
        .get("bypassed")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|id| prompt.contains_key(*id))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    bypassed.sort();
    bypassed.dedup();
    let mut workflow = Workflow {
        id: format!("recipe:{server}:{path}"),
        name,
        source: WorkflowSource::Preset,
        prompt,
        original: None,
        issues: Vec::new(),
        pinned,
        bypassed,
        updated: 0,
        server: Some(server.to_string()),
        server_file: Some(path.to_string()),
        server_revision: Some(revision),
        synced_hash: None,
        opens_in_app_mode: true,
    };
    if let Ok(sig) = hash_workflow_state(&workflow) {
        if is_saved_state_signature(Some(&sig)) {
            workflow.synced_hash = Some(sig);
        }
    }
    Some(workflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_name_cleans_paths_reserved_words_and_unicode() {
        assert_eq!(safe_name("  ..My / Workflow: v2?.. "), "My Workflow v2");
        assert_eq!(safe_name("CON.json"), "_CON.json");
        assert_eq!(safe_name("///..."), "Untitled");
        assert_eq!(safe_name("猫 Portrait (2)"), "猫 Portrait (2)");
    }
}
