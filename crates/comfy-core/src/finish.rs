//! The upscale a Create run can end with, so one job makes the finished picture: the
//! picture the workflow saves goes through a 4x upscale model before it is saved, and
//! "Refine" also gives it a light pass with the same model at 2x to redraw fine detail.
//! The nodes are added to the run only, never to the workflow, and carry a title that
//! marks them, so a take made this way can say how it was finished.

use crate::types::{NodeDefinitions, Prompt, PromptMeta, PromptNode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// How a Create run ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    /// The picture as the workflow makes it.
    #[default]
    Off,
    /// Through a 4x upscale model.
    Upscale,
    /// Through the 4x model, back to 2x, then a light pass with the workflow's own model.
    Refine,
}

impl Finish {
    pub const ALL: [Finish; 3] = [Finish::Off, Finish::Upscale, Finish::Refine];

    pub fn label(self) -> &'static str {
        match self {
            Finish::Off => "Off",
            Finish::Upscale => "4×",
            Finish::Refine => "2× refined",
        }
    }
}

/// Every node this adds starts its title with this, so it can be found again.
const MARK: &str = "Studio finish: ";
/// How much the refine pass may change: enough for crisp detail, too little to redraw.
const REFINE_DENOISE: f64 = 0.3;

/// The upscale model files the server has.
pub fn upscaler_files(defs: &NodeDefinitions) -> Vec<String> {
    let probe: Prompt = BTreeMap::from([(
        "probe".to_string(),
        node("UpscaleModelLoader", json!({"model_name": "\u{0}"}), "probe"),
    )]);
    crate::workflows::missing_models(&probe, defs)
        .into_iter()
        .next()
        .map(|m| m.options)
        .unwrap_or_default()
}

/// The upscaler that suits a picture: an anime model for anime, else a general one.
pub fn pick_upscaler(files: &[String], anime: bool) -> Option<String> {
    let lc = |f: &String| f.to_ascii_lowercase();
    let is_anime = |f: &String| lc(f).contains("anime");
    let x4 = |f: &String| {
        let l = lc(f);
        l.contains("x4") || l.contains("4x")
    };
    let pick = if anime {
        files.iter().find(|f| is_anime(f) && x4(f)).or_else(|| files.iter().find(|f| is_anime(f)))
    } else {
        files
            .iter()
            .find(|f| !is_anime(f) && lc(f).contains("x4plus"))
            .or_else(|| files.iter().find(|f| !is_anime(f) && x4(f)))
            .or_else(|| files.iter().find(|f| !is_anime(f)))
    };
    pick.or_else(|| files.iter().find(|f| x4(f))).or(files.first()).cloned()
}

/// Whether the saved picture already comes through a learned upscale model (an
/// `ImageUpscaleWithModel` or SeedVR2 node anywhere upstream of the saved
/// picture, even through resize nodes in between). A disconnected upscale
/// branch that never reaches the save does not count.
pub fn output_chain_has_upscale(prompt: &Prompt) -> bool {
    let Some((_, picture)) = saved_picture(prompt) else {
        return false;
    };
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut pending: Vec<Value> = vec![picture];
    while let Some(value) = pending.pop() {
        let Some((src, _)) = crate::workflows::as_link(&value, prompt) else {
            continue;
        };
        if !seen.insert(src.clone()) {
            continue;
        }
        let Some(node) = prompt.get(&src) else {
            continue;
        };
        let class = node.class_type.to_ascii_lowercase();
        if class == "imageupscalewithmodel" || class.contains("seedvr2") {
            return true;
        }
        pending.extend(node.inputs.values().cloned());
    }
    false
}

/// Which finishes a workflow can take: none without a saved picture or an upscaler on the
/// server, none when the picture already ends with a learned upscale of its own, and
/// Refine only when the picture comes from a plain sampler it can reuse.
pub fn finishes_for(prompt: &Prompt, has_upscaler: bool) -> Vec<Finish> {
    if !has_upscaler
        || saved_picture(prompt).is_none()
        || is_finished(prompt)
        || output_chain_has_upscale(prompt)
    {
        return Vec::new();
    }
    let mut out = vec![Finish::Off, Finish::Upscale];
    if refine_parts(prompt).is_some() {
        out.push(Finish::Refine);
    }
    out
}

/// Whether a prompt already ends with a finish of ours.
pub fn is_finished(prompt: &Prompt) -> bool {
    finish_of(prompt) != Finish::Off
}

/// How a run was finished, from the nodes it carries.
pub fn finish_of(prompt: &Prompt) -> Finish {
    let titles: Vec<&str> = prompt
        .values()
        .filter_map(|n| n._meta.as_ref()?.title.as_deref())
        .filter_map(|t| t.strip_prefix(MARK))
        .collect();
    if titles.iter().any(|t| t.starts_with("refine")) {
        Finish::Refine
    } else if !titles.is_empty() {
        Finish::Upscale
    } else {
        Finish::Off
    }
}

/// The prompt with its saved picture sent through `finish` first. `None` when the
/// workflow can't take it.
pub fn with_finish(prompt: &Prompt, finish: Finish, upscaler: &str) -> Option<Prompt> {
    if finish == Finish::Off {
        return Some(prompt.clone());
    }
    if output_chain_has_upscale(prompt) {
        return None;
    }
    let (save_id, picture) = saved_picture(prompt)?;
    let mut out = prompt.clone();
    let mut next = next_id(prompt);
    let mut add = |out: &mut Prompt, n: PromptNode| {
        let id = next.to_string();
        next += 1;
        out.insert(id.clone(), n);
        id
    };
    let loader = add(&mut out, node("UpscaleModelLoader", json!({"model_name": upscaler}), "upscale model"));
    let upscaled = add(
        &mut out,
        node(
            "ImageUpscaleWithModel",
            json!({"upscale_model": [loader, 0], "image": picture}),
            "upscale 4x",
        ),
    );
    let mut last = json!([upscaled, 0]);
    if finish == Finish::Refine {
        let parts = refine_parts(prompt)?;
        let half = add(
            &mut out,
            node(
                "ImageScaleBy",
                json!({"image": last, "upscale_method": "lanczos", "scale_by": 0.5}),
                "refine size",
            ),
        );
        let encoded = add(
            &mut out,
            node(
                "VAEEncodeTiled",
                json!({"pixels": [half, 0], "vae": parts.vae, "tile_size": 1024, "overlap": 64,
                       "temporal_size": 64, "temporal_overlap": 8}),
                "refine encode",
            ),
        );
        let mut inputs = parts.sampler.inputs.clone();
        inputs.insert("latent_image".into(), json!([encoded, 0]));
        inputs.insert("denoise".into(), json!(REFINE_DENOISE));
        let sampler = add(
            &mut out,
            PromptNode {
                class_type: parts.sampler.class_type.clone(),
                inputs,
                _meta: Some(PromptMeta { title: Some(format!("{MARK}refine pass")) }),
            },
        );
        let decoded = add(
            &mut out,
            node(
                "VAEDecodeTiled",
                json!({"samples": [sampler, 0], "vae": parts.vae, "tile_size": 1024, "overlap": 64,
                       "temporal_size": 64, "temporal_overlap": 8}),
                "refine decode",
            ),
        );
        last = json!([decoded, 0]);
    }
    out.get_mut(&save_id)?.inputs.insert("images".into(), last);
    Some(out)
}

/// The one SaveImage in a prompt and the link it saves.
fn saved_picture(prompt: &Prompt) -> Option<(String, Value)> {
    let mut saves = prompt
        .iter()
        .filter(|(_, n)| n.class_type == "SaveImage")
        .filter_map(|(id, n)| Some((id.clone(), n.inputs.get("images").filter(|v| v.is_array())?.clone())));
    let one = saves.next()?;
    saves.next().is_none().then_some(one)
}

struct RefineParts<'a> {
    sampler: &'a PromptNode,
    vae: Value,
}

/// The sampler and VAE behind the saved picture, when it comes straight from a KSampler
/// through a VAE decode.
fn refine_parts(prompt: &Prompt) -> Option<RefineParts<'_>> {
    let (_, picture) = saved_picture(prompt)?;
    let decode = prompt.get(picture.get(0)?.as_str()?)?;
    if !decode.class_type.starts_with("VAEDecode") {
        return None;
    }
    let vae = decode.inputs.get("vae").filter(|v| v.is_array())?.clone();
    let sampler = prompt.get(decode.inputs.get("samples")?.get(0)?.as_str()?)?;
    let has = |k: &str| sampler.inputs.contains_key(k);
    (sampler.class_type == "KSampler" && has("model") && has("positive") && has("negative"))
        .then_some(RefineParts { sampler, vae })
}

fn next_id(prompt: &Prompt) -> u64 {
    prompt.keys().filter_map(|k| k.parse::<u64>().ok()).max().unwrap_or(0).max(899) + 1
}

fn node(class: &str, inputs: Value, title: &str) -> PromptNode {
    PromptNode {
        class_type: class.into(),
        inputs: serde_json::from_value(inputs).unwrap_or_default(),
        _meta: Some(PromptMeta { title: Some(format!("{MARK}{title}")) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{NodeDefinition, NodeInputsSpec};

    fn anima() -> Prompt {
        crate::workflows::starter_workflows()
            .into_iter()
            .find(|w| w.id == "starter-anima-dit")
            .expect("anima starter")
            .prompt
    }

    #[test]
    fn upscale_and_refine_end_the_run_and_save_the_finished_picture() {
        let p = anima();
        assert_eq!(finishes_for(&p, true), Finish::ALL);
        assert!(finishes_for(&p, false).is_empty());

        let up = with_finish(&p, Finish::Upscale, "RealESRGAN_x4plus_anime_6B.pth").unwrap();
        assert_eq!(up.len(), p.len() + 2);
        let save = up.values().find(|n| n.class_type == "SaveImage").unwrap();
        let from = &up[save.inputs["images"][0].as_str().unwrap()];
        assert_eq!(from.class_type, "ImageUpscaleWithModel");
        assert_eq!(finish_of(&up), Finish::Upscale);
        assert!(finishes_for(&up, true).is_empty(), "a finished run is not finished twice");

        let refined = with_finish(&p, Finish::Refine, "RealESRGAN_x4plus_anime_6B.pth").unwrap();
        assert_eq!(finish_of(&refined), Finish::Refine);
        let save = refined.values().find(|n| n.class_type == "SaveImage").unwrap();
        let decode = &refined[save.inputs["images"][0].as_str().unwrap()];
        assert_eq!(decode.class_type, "VAEDecodeTiled");
        let pass = &refined[decode.inputs["samples"][0].as_str().unwrap()];
        assert_eq!(pass.class_type, "KSampler");
        assert_eq!(pass.inputs["denoise"], json!(REFINE_DENOISE));
        // The pass reuses the workflow's model and prompts.
        let main = p.values().find(|n| n.class_type == "KSampler").unwrap();
        for k in ["model", "positive", "negative", "steps", "cfg"] {
            assert_eq!(pass.inputs[k], main.inputs[k], "{k}");
        }
        // Every link points at a node that exists.
        for n in refined.values() {
            for v in n.inputs.values() {
                if let Some(id) = v.get(0).and_then(Value::as_str).filter(|_| v.is_array()) {
                    assert!(refined.contains_key(id), "dangling link to {id}");
                }
            }
        }
        assert_eq!(with_finish(&p, Finish::Off, "x").unwrap(), p);
    }

    #[test]
    fn a_custom_sampler_takes_the_upscale_but_not_the_refine() {
        let p: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "SamplerCustomAdvanced", "inputs": {"noise": ["2", 0]}},
            "8": {"class_type": "VAEDecode", "inputs": {"samples": ["1", 0], "vae": ["3", 0]}},
            "9": {"class_type": "SaveImage", "inputs": {"images": ["8", 0]}}
        }))
        .unwrap();
        assert_eq!(finishes_for(&p, true), [Finish::Off, Finish::Upscale]);
        assert!(with_finish(&p, Finish::Refine, "x.pth").is_none());
        let video: Prompt = serde_json::from_value(json!({
            "9": {"class_type": "SaveVideo", "inputs": {"video": ["8", 0]}}
        }))
        .unwrap();
        assert!(finishes_for(&video, true).is_empty());
    }

    /// A split Krea-style graph: the saved picture already goes through a learned
    /// upscale and then a 0.375 resize, so an extra Finish would upscale twice.
    fn krea_with_upscale_then_resize() -> Prompt {
        serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "krea2_turbo_fp8_scaled.safetensors"}},
            "2": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["1", 0], "lora_name": "detail.safetensors", "strength_model": 0.55}},
            "3": {"class_type": "KSampler", "inputs": {"model": ["2", 0], "steps": 9, "cfg": 1.0, "sampler_name": "euler", "scheduler": "simple"}},
            "4": {"class_type": "VAEDecode", "inputs": {"samples": ["3", 0], "vae": ["1", 2]}},
            "5": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}},
            "6": {"class_type": "ImageUpscaleWithModel", "inputs": {"upscale_model": ["5", 0], "image": ["4", 0]}},
            "7": {"class_type": "ImageScaleBy", "inputs": {"image": ["6", 0], "upscale_method": "lanczos", "scale_by": 0.375}},
            "8": {"class_type": "SaveImage", "inputs": {"images": ["7", 0], "filename_prefix": "x"}}
        }))
        .unwrap()
    }

    #[test]
    fn a_saved_upscale_through_a_resize_blocks_a_second_finish() {
        let p = krea_with_upscale_then_resize();
        assert!(output_chain_has_upscale(&p));
        assert!(finishes_for(&p, true).is_empty());
        assert!(with_finish(&p, Finish::Upscale, "x.pth").is_none());
        assert!(with_finish(&p, Finish::Refine, "x.pth").is_none());
        assert_eq!(with_finish(&p, Finish::Off, "x.pth").unwrap(), p);
    }

    #[test]
    fn a_disconnected_upscale_branch_does_not_block_a_finish() {
        let mut p = krea_with_upscale_then_resize();
        // Rewire the save straight from the decode; the upscale and resize branch
        // now feeds nothing the save shows.
        p.get_mut("8").unwrap().inputs.insert("images".into(), json!(["4", 0]));
        assert!(!output_chain_has_upscale(&p));
        assert_eq!(finishes_for(&p, true), [Finish::Off, Finish::Upscale]);
        assert!(with_finish(&p, Finish::Upscale, "x.pth").is_some());
    }

    #[test]
    fn the_upscaler_suits_the_picture() {
        let files: Vec<String> = ["4x-UltraSharp.pth", "RealESRGAN_x4plus.pth", "RealESRGAN_x4plus_anime_6B.pth"]
            .map(String::from)
            .to_vec();
        assert_eq!(pick_upscaler(&files, true).as_deref(), Some("RealESRGAN_x4plus_anime_6B.pth"));
        assert_eq!(pick_upscaler(&files, false).as_deref(), Some("RealESRGAN_x4plus.pth"));
        assert_eq!(pick_upscaler(&files[..1], true).as_deref(), Some("4x-UltraSharp.pth"));
        assert_eq!(pick_upscaler(&[], true), None);

        let mut defs = NodeDefinitions::new();
        defs.insert(
            "UpscaleModelLoader".into(),
            NodeDefinition {
                input: NodeInputsSpec {
                    required: BTreeMap::from([("model_name".into(), json!([files]))]),
                    optional: BTreeMap::new(),
                },
                ..Default::default()
            },
        );
        assert_eq!(upscaler_files(&defs), files);
        assert!(upscaler_files(&NodeDefinitions::new()).is_empty());
    }
}
