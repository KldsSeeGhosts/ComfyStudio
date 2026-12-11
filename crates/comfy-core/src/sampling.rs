//! Sampling profiles for distilled model files, matched by file name.
//!
//! A distilled model was trained to run at few steps and low CFG. A workflow
//! saved for the full model would otherwise run the distilled file at
//! full-model settings. This table says what a distilled file should run at
//! instead. Picking a model file never rewrites dimensions or sampler values
//! on its own: the profile is only a recommendation the person applies
//! explicitly, and loading a workflow never rewrites its saved values.
use crate::capabilities::{ModelFamily, model_family};
use crate::types::Prompt;
use crate::workflows::as_link;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};

/// Recommended sampler values for one distilled model file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplingProfile {
    pub steps: u32,
    pub cfg: f64,
    pub sampler_name: &'static str,
    pub scheduler: &'static str,
}

impl SamplingProfile {
    /// The values as `(input key, JSON value)` pairs, in a fixed order.
    pub fn values(self) -> [(&'static str, Value); 4] {
        [
            ("steps", Value::from(self.steps)),
            ("cfg", Value::from(self.cfg)),
            ("sampler_name", Value::from(self.sampler_name)),
            ("scheduler", Value::from(self.scheduler)),
        ]
    }
}

/// Anima Turbo runs in 10 steps at CFG 1, where the full Anima model takes
/// about 30 steps at CFG 4.
pub const ANIMA_TURBO: SamplingProfile = SamplingProfile {
    steps: 10,
    cfg: 1.0,
    sampler_name: "euler",
    scheduler: "simple",
};

/// Krea 2 Turbo runs in 8 steps at CFG 1, the values in ComfyUI's own
/// Krea 2 Turbo template subgraph.
pub const KREA2_TURBO: SamplingProfile = SamplingProfile {
    steps: 8,
    cfg: 1.0,
    sampler_name: "euler",
    scheduler: "simple",
};

struct SamplingRule {
    family: ModelFamily,
    name_matches: fn(&str) -> bool,
    profile: SamplingProfile,
}

fn is_turbo(file_name: &str) -> bool {
    file_name.contains("turbo")
}

/// One row per distilled family. Add a row here when another one lands.
const SAMPLING_RULES: &[SamplingRule] = &[
    SamplingRule {
        family: ModelFamily::Anima,
        name_matches: is_turbo,
        profile: ANIMA_TURBO,
    },
    SamplingRule {
        family: ModelFamily::Krea2,
        name_matches: is_turbo,
        profile: KREA2_TURBO,
    },
];

/// The recommended sampling for `name`, when the file is a distilled model
/// with a rule above. The match is case-insensitive and uses the file name
/// only, so `One obsession_animaV5turbo.safetensors` and
/// `Anima-Turbo-v1.1.safetensors` both count as Anima Turbo.
pub fn sampling_profile_for_model(name: &str) -> Option<SamplingProfile> {
    let file_name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    let family = model_family(name);
    SAMPLING_RULES
        .iter()
        .find(|rule| rule.family == family && (rule.name_matches)(&file_name))
        .map(|rule| rule.profile)
}

/// The sampler nodes fed by the model loader at `model_node`: every sampler
/// downstream of it, through any nodes in between. When no sampler is
/// downstream, every sampler in the graph is returned, since a single-sampler
/// workflow still has one sampler for this model.
pub fn sampler_nodes_for_model(prompt: &Prompt, model_node: &str) -> Vec<String> {
    let is_sampler = |node_id: &str| {
        prompt
            .get(node_id)
            .is_some_and(|n| n.class_type.to_ascii_lowercase().contains("sampler"))
    };
    let mut seen: HashSet<String> = HashSet::from([model_node.to_string()]);
    let mut queue: VecDeque<String> = VecDeque::from([model_node.to_string()]);
    let mut samplers: Vec<String> = Vec::new();
    while let Some(current) = queue.pop_front() {
        for (id, node) in prompt {
            if seen.contains(id) {
                continue;
            }
            let fed_by_current = node
                .inputs
                .values()
                .any(|v| as_link(v, prompt).is_some_and(|(src, _)| src == current));
            if fed_by_current {
                seen.insert(id.clone());
                if is_sampler(id) {
                    samplers.push(id.clone());
                }
                queue.push_back(id.clone());
            }
        }
    }
    if samplers.is_empty() {
        samplers = prompt.keys().filter(|id| is_sampler(id)).cloned().collect();
    }
    samplers.sort();
    samplers
}

/// The prompt with one sampler profile written into every sampler fed by the
/// loader at `model_node`, for the input keys each sampler already has. This
/// is the explicit opt-in behind the model picker's recommendation; picking
/// the model file alone never calls it.
pub fn apply_sampling_profile(prompt: &Prompt, model_node: &str, profile: SamplingProfile) -> Prompt {
    let mut out = prompt.clone();
    for node_id in sampler_nodes_for_model(prompt, model_node) {
        let Some(node) = out.get_mut(&node_id) else {
            continue;
        };
        for (key, value) in profile.values() {
            if node.inputs.contains_key(key) {
                node.inputs.insert(key.to_string(), value);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn anima_turbo_files_get_the_turbo_profile() {
        for name in [
            "One obsession_animaV5turbo.safetensors",
            "Anima-Turbo-v1.1.safetensors",
            "ANIMA_TURBO.safetensors",
            "anima_v5Turbo.safetensors",
            "models/diffusion_models/Anima-Turbo.safetensors",
        ] {
            assert_eq!(
                sampling_profile_for_model(name),
                Some(ANIMA_TURBO),
                "{name}"
            );
        }
        let values = ANIMA_TURBO.values();
        assert_eq!(values[0], ("steps", json!(10)));
        assert_eq!(values[1], ("cfg", json!(1.0)));
        assert_eq!(values[2], ("sampler_name", json!("euler")));
        assert_eq!(values[3], ("scheduler", json!("simple")));
    }

    #[test]
    fn krea2_turbo_files_get_the_turbo_profile() {
        for name in [
            "krea2_turbo_fp8_scaled.safetensors",
            "Krea2-Turbo.safetensors",
            "krea_2_turbo_int8.safetensors",
            "models/diffusion_models/SickOllie_Krea2Turbo.safetensors",
        ] {
            assert_eq!(
                sampling_profile_for_model(name),
                Some(KREA2_TURBO),
                "{name}"
            );
        }
        let values = KREA2_TURBO.values();
        assert_eq!(values[0], ("steps", json!(8)));
        assert_eq!(values[1], ("cfg", json!(1.0)));
        assert_eq!(values[2], ("sampler_name", json!("euler")));
        assert_eq!(values[3], ("scheduler", json!("simple")));
    }

    #[test]
    fn other_files_get_no_profile() {
        // The full Anima model keeps the workflow's own values.
        assert_eq!(
            sampling_profile_for_model("anima-base-v1.0.safetensors"),
            None
        );
        // "turbo" in another family has no rule yet.
        assert_eq!(sampling_profile_for_model("flux1-turbo.safetensors"), None);
        assert_eq!(
            sampling_profile_for_model("sd_xl_base_1.0.safetensors"),
            None
        );
        // Animagine is SDXL, not Anima, even with turbo in the name.
        assert_eq!(
            sampling_profile_for_model("animagine-xl-turbo.safetensors"),
            None
        );
        // The Sick Ollie checkpoint keeps the workflow's own values.
        assert_eq!(
            sampling_profile_for_model("sick_ollie_krea2_mxfp8.safetensors"),
            None
        );
        // Flux Krea dev is Flux, not Krea 2, even with turbo in the name.
        assert_eq!(
            sampling_profile_for_model("flux1-krea-dev-turbo.safetensors"),
            None
        );
    }

    #[test]
    fn sampler_nodes_are_the_ones_downstream_of_the_loader() {
        let prompt: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "anima-base-v1.0.safetensors"}},
            "2": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["1", 0], "lora_name": "x.safetensors"}},
            "7": {"class_type": "KSampler", "inputs": {"model": ["2", 0], "steps": 30}},
            "8": {"class_type": "KSampler", "inputs": {"model": ["9", 0], "steps": 30}},
            "9": {"class_type": "UNETLoader", "inputs": {"unet_name": "other.safetensors"}}
        }))
        .unwrap();
        assert_eq!(sampler_nodes_for_model(&prompt, "1"), ["7"]);
        assert_eq!(sampler_nodes_for_model(&prompt, "9"), ["8"]);
    }

    #[test]
    fn applying_the_turbo_profile_sets_ten_steps_on_fed_samplers_only() {
        // A Turbo graph with a 10-step main pass (once applied) and a short
        // er_sde second pass downstream of the same loader.
        let prompt: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "anima-base-v1.0.safetensors"}},
            "7": {"class_type": "KSampler", "inputs": {"model": ["1", 0], "steps": 30, "cfg": 4.0, "sampler_name": "dpmpp_2m", "scheduler": "karras"}},
            "8": {"class_type": "KSamplerAdvanced", "inputs": {"model": ["7", 0], "steps": 5, "cfg": 4.0, "sampler_name": "er_sde", "scheduler": "karras"}},
            "9": {"class_type": "KSampler", "inputs": {"model": ["10", 0], "steps": 30, "cfg": 4.0, "sampler_name": "dpmpp_2m", "scheduler": "karras"}},
            "10": {"class_type": "UNETLoader", "inputs": {"unet_name": "other.safetensors"}}
        }))
        .unwrap();
        let out = apply_sampling_profile(&prompt, "1", ANIMA_TURBO);
        for id in ["7", "8"] {
            assert_eq!(out[id].inputs["steps"], json!(10), "{id} steps");
            assert_eq!(out[id].inputs["cfg"], json!(1.0), "{id} cfg");
            assert_eq!(out[id].inputs["sampler_name"], json!("euler"), "{id} sampler");
            assert_eq!(out[id].inputs["scheduler"], json!("simple"), "{id} scheduler");
        }
        // The sampler fed by the other loader keeps its own values.
        assert_eq!(out["9"].inputs, prompt["9"].inputs);
        // Applying a profile never changes the file the loader names.
        assert_eq!(out["1"].inputs["unet_name"], prompt["1"].inputs["unet_name"]);
    }

    #[test]
    fn sampler_nodes_fall_back_to_every_sampler() {
        let prompt: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "anima-base-v1.0.safetensors"}},
            "7": {"class_type": "KSampler", "inputs": {"steps": 30}}
        }))
        .unwrap();
        assert_eq!(sampler_nodes_for_model(&prompt, "1"), ["7"]);
    }
}
