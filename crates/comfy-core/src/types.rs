use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type Prompt = BTreeMap<String, PromptNode>;
pub type NodeDefinitions = BTreeMap<String, NodeDefinition>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromptMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromptNode {
    pub class_type: String,
    pub inputs: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub _meta: Option<PromptMeta>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeInputOrder {
    #[serde(default)]
    pub required: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeInputsSpec {
    #[serde(default)]
    pub required: BTreeMap<String, Value>,
    #[serde(default)]
    pub optional: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeDefinition {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub input: NodeInputsSpec,
    #[serde(default)]
    pub input_order: Option<NodeInputOrder>,
    #[serde(default)]
    pub output: Option<Vec<String>>,
    #[serde(default)]
    pub output_name: Option<Vec<String>>,
    #[serde(default)]
    pub output_node: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowSource {
    Starter,
    Server,
    Imported,
    Preset,
    Result,
}

impl WorkflowSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Starter => "Starter",
            Self::Server => "Server",
            Self::Imported => "Imported",
            Self::Preset => "Recipe",
            Self::Result => "Result",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub source: WorkflowSource,
    pub prompt: Prompt,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Value>,
    #[serde(default)]
    pub issues: Vec<String>,
    #[serde(default)]
    pub pinned: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bypassed: Vec<String>,
    #[serde(default)]
    pub updated: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_revision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_hash: Option<String>,
    /// True when the workflow carries ComfyUI App Mode metadata or the user defaults it to App Mode.
    #[serde(default)]
    pub opens_in_app_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlGroup {
    Prompt,
    ReferenceImages,
    Image,
    Sampling,
    Other,
}

impl ControlGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prompt => "Prompt",
            Self::ReferenceImages => "Reference images",
            Self::Image => "Size & batch",
            Self::Sampling => "Sampling",
            Self::Other => "Other inputs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    Text,
    Number,
    Boolean,
    Select,
    Image,
    Json,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: String,
    pub node_id: String,
    pub node_title: String,
    pub key: String,
    pub label: String,
    pub value: Value,
    pub kind: ControlKind,
    pub group: ControlGroup,
    #[serde(default)]
    pub options: Vec<Value>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeedMode {
    Random,
    Fixed,
    Increment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputMode {
    Workflow,
    Save,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewMethod {
    Auto,
    Latent2rgb,
    Taesd,
    None,
}

impl PreviewMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Latent2rgb => "latent2rgb",
            Self::Taesd => "taesd",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub filename: String,
    #[serde(default)]
    pub subfolder: String,
    #[serde(default = "default_asset_kind", rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub revision: Option<String>,
}

fn default_asset_kind() -> String {
    "output".into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

impl MediaKind {
    pub fn from_filename(name: &str) -> Self {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "mp4" | "webm" | "mov" | "mkv" => Self::Video,
            "wav" | "mp3" | "flac" | "ogg" => Self::Audio,
            _ => Self::Image,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenerationResult {
    pub id: String,
    pub prompt_id: String,
    pub node_id: String,
    pub asset: Asset,
    pub prompt: Prompt,
    pub title: String,
    pub workflow: String,
    pub created: u64,
    pub duration_secs: Option<f64>,
    pub dimensions: Option<Dimensions>,
    pub media: MediaKind,
    pub server: String,
    pub by_studio: bool,
    #[serde(default)]
    pub action: ActionKind,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub animated: bool,
    #[serde(default)]
    pub frame_rate: Option<f32>,
    #[serde(default)]
    pub frame_count: Option<u32>,
    #[serde(default)]
    pub input_ref: Option<String>,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    #[default]
    Create,
    Vary,
    Edit,
    Upscale,
    Animate,
}

impl ActionKind {
    pub const ALL: [Self; 5] = [
        Self::Create,
        Self::Vary,
        Self::Edit,
        Self::Upscale,
        Self::Animate,
    ];
    pub fn label(self) -> &'static str {
        ["Create", "Vary", "Edit", "Upscale", "Animate"][self as usize]
    }
    pub fn cta(self) -> &'static str {
        if self == Self::Create {
            "Generate"
        } else {
            self.label()
        }
    }
    pub fn lineage_label(self) -> &'static str {
        ["", "Variation", "Edit", "Upscaled", "Animated"][self as usize]
    }
    pub fn running_label(self) -> &'static str {
        ["Generating", "Varying", "Editing", "Upscaling", "Animating"][self as usize]
    }
    pub fn needs_source(self) -> bool {
        self != Self::Create
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub server: String,
    pub created: u64,
    pub updated: u64,
    pub takes: std::sync::Arc<[std::sync::Arc<GenerationResult>]>,
    pub compare: Vec<String>,
    /// History can outlive a deleted output. Do not re-import removed takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceStats {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub device_type: String,
    #[serde(default)]
    pub vram_total: u64,
    #[serde(default)]
    pub vram_free: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub comfyui_version: String,
    #[serde(default)]
    pub python_version: String,
    #[serde(default)]
    pub ram_total: u64,
    #[serde(default)]
    pub ram_free: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerStats {
    #[serde(default)]
    pub system: SystemInfo,
    #[serde(default)]
    pub devices: Vec<DeviceStats>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub ssh: String,
    #[serde(default)]
    pub service: String,
    /// Startup arguments managed for local/SSH launches (Comfy Desktop ArgsBuilder parity).
    #[serde(default)]
    pub launch_args: Vec<String>,
}

impl Default for ConnectionProfile {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "ComfyUI server".into(),
            url: "http://127.0.0.1:8188".into(),
            ssh: String::new(),
            service: "comfyui.service".into(),
            launch_args: vec!["--preview-method".into(), "auto".into()],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceState {
    Unset,
    Unknown,
    Active,
    Inactive,
    Activating,
    Deactivating,
    Failed,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SocketEvent {
    Session(String),
    Connection {
        state: ConnectionState,
        message: Option<String>,
    },
    ExecutionStart {
        prompt_id: String,
    },
    Executing {
        prompt_id: Option<String>,
        node_id: Option<String>,
    },
    Progress {
        value: u32,
        max: u32,
        node_id: Option<String>,
        /// Newer servers name the prompt; older ones leave it out.
        prompt_id: Option<String>,
    },
    Preview {
        mime: String,
        bytes: Vec<u8>,
    },
    ExecutionSuccess {
        prompt_id: Option<String>,
    },
    ExecutionError {
        prompt_id: Option<String>,
        node_id: Option<String>,
        node_type: Option<String>,
        exception_type: Option<String>,
        message: String,
    },
    ExecutionInterrupted {
        prompt_id: Option<String>,
    },
    StatusChanged,
}

/// Reads `/object_info` one node at a time, so a custom node with an unusual shape
/// (a combo list among its outputs, a `null` where a map belongs) doesn't hide every
/// other node. Returns the definitions and how many nodes couldn't be read at all.
pub fn parse_node_definitions(value: Value) -> (NodeDefinitions, usize) {
    let Value::Object(map) = value else {
        return (NodeDefinitions::new(), 0);
    };
    let mut defs = NodeDefinitions::new();
    let mut skipped = 0;
    for (name, mut node) in map {
        if let Value::Object(n) = &mut node {
            for key in ["output", "output_name"] {
                match n.get_mut(key) {
                    Some(Value::Array(items)) => {
                        for item in items.iter_mut() {
                            if !item.is_string() {
                                // Classic nodes may return a list of options as a
                                // combo output; the type is a combo either way.
                                *item = Value::String("COMBO".into());
                            }
                        }
                    }
                    Some(Value::String(_)) | None => {}
                    Some(_) => {
                        n.remove(key);
                    }
                }
                if let Some(Value::String(one)) = n.get(key).cloned() {
                    n.insert(key.into(), Value::Array(vec![Value::String(one)]));
                }
            }
            for key in ["display_name", "category", "description"] {
                if n.get(key).is_some_and(|v| !v.is_string()) {
                    n.remove(key);
                }
            }
            if n.get("output_node").is_some_and(|v| !v.is_boolean()) {
                let on = n.get("output_node").is_some_and(|v| v.as_i64() == Some(1));
                n.insert("output_node".into(), Value::Bool(on));
            }
            match n.get_mut("input") {
                Some(Value::Object(input)) => {
                    for part in ["required", "optional"] {
                        if input.get(part).is_some_and(|v| !v.is_object()) {
                            input.remove(part);
                        }
                    }
                }
                Some(_) => {
                    n.remove("input");
                }
                None => {}
            }
            if let Some(Value::Object(order)) = n.get_mut("input_order") {
                for part in ["required", "optional"] {
                    if let Some(Value::Array(keys)) = order.get_mut(part) {
                        keys.retain(Value::is_string);
                    } else {
                        order.remove(part);
                    }
                }
            } else {
                n.remove("input_order");
            }
        }
        match serde_json::from_value::<NodeDefinition>(node) {
            Ok(def) => {
                defs.insert(name, def);
            }
            Err(_) => skipped += 1,
        }
    }
    (defs, skipped)
}

#[cfg(test)]
mod node_info_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_odd_custom_node_doesnt_hide_the_rest() {
        let info = json!({
            "KSampler": {"input": {"required": {"seed": ["INT"]}}, "output": ["LATENT"], "output_node": false},
            "ImpactSchedulerAdapter": {
                "input": {"required": {"scheduler": [["normal", "karras"]]}, "optional": null},
                "output": [["normal", "karras"]],
                "output_name": [["normal", "karras"]],
                "display_name": null,
                "input_order": {"required": ["scheduler"], "optional": null}
            },
            "Broken": "not a node"
        });
        let (defs, skipped) = parse_node_definitions(info);
        assert_eq!(skipped, 1);
        assert_eq!(defs.len(), 2);
        assert_eq!(defs["ImpactSchedulerAdapter"].output.as_deref(), Some(&["COMBO".to_string()][..]));
        assert!(defs["ImpactSchedulerAdapter"].input.required.contains_key("scheduler"));
    }
}
