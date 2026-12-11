//! Compact opt-in preset choices for four known workflow shapes.
//!
//! Each lead is matched against the draft graph itself: the checkpoint file
//! name (basename, case-insensitive, either path separator), the connected
//! sampler passes in the active output ancestry, and the exact values the
//! lead ran with. Node ids and workflow titles never take part. Discovery
//! only reads the graph, so loading a workflow changes nothing, and applying
//! a choice rewrites only the one field the choice names. Anything stale,
//! disabled (bypassed), ambiguous or off-pattern yields no choices and
//! refuses to apply.
use crate::types::Prompt;
use crate::workflows::as_link;
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};

/// One tappable choice: a stable id for apply-by-id, a label that names the
/// actual change from the values the draft carries now, and whether the
/// draft already runs that way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetChoice {
    pub id: String,
    pub label: String,
    pub selected: bool,
}

const TURBO_FILE: &str = "one obsession_animav5turbo.safetensors";
const AESTHETIC_FILE: &str = "anima_aestheticv11.safetensors";
const JANIMA_FILE: &str = "anima_final_v2_bf16.safetensors";
const JANIMA_LORA: &str = "bunnyslop_ani_v777.safetensors";
const KREA_FILE: &str = "sick_ollie_krea2_mxfp8.safetensors";
const KREA_SDA: &str = "krea2_turbo_sda_v1.0_comfy.safetensors";
const KREA_MANGA: &str = "anime-sketch-style-krea-krea-2-base-epoch-11.safetensors";

fn basename_lower(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase()
}

fn class_lower<'a>(prompt: &'a Prompt, id: &str) -> String {
    prompt
        .get(id)
        .map(|n| n.class_type.to_ascii_lowercase())
        .unwrap_or_default()
}

fn num(prompt: &Prompt, id: &str, key: &str) -> Option<f64> {
    prompt.get(id)?.inputs.get(key)?.as_f64()
}

fn int_is(prompt: &Prompt, id: &str, key: &str, expected: i64) -> bool {
    num(prompt, id, key).is_some_and(|v| v == expected as f64 && v.fract() == 0.0)
}

fn num_is(prompt: &Prompt, id: &str, key: &str, expected: f64) -> bool {
    num(prompt, id, key).is_some_and(|v| v == expected)
}

fn str_is(prompt: &Prompt, id: &str, key: &str, expected: &str) -> bool {
    prompt
        .get(id)
        .and_then(|n| n.inputs.get(key))
        .and_then(Value::as_str)
        == Some(expected)
}

fn str_of<'a>(prompt: &'a Prompt, id: &str, key: &str) -> Option<&'a str> {
    prompt.get(id)?.inputs.get(key)?.as_str()
}

/// The node linked into `key` of node `id`, when that input is a link.
fn link_of(prompt: &Prompt, id: &str, key: &str) -> Option<String> {
    let value = prompt.get(id)?.inputs.get(key)?;
    as_link(value, prompt).map(|(src, _)| src)
}

/// Every node reachable backwards from the graph's output nodes.
fn output_ancestry(prompt: &Prompt) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for (id, node) in prompt {
        let lc = node.class_type.to_ascii_lowercase();
        if lc.contains("saveimage") || lc.contains("previewimage") {
            seen.insert(id.clone());
            queue.push_back(id.clone());
        }
    }
    while let Some(current) = queue.pop_front() {
        let Some(node) = prompt.get(&current) else {
            continue;
        };
        for value in node.inputs.values() {
            if let Some((src, _)) = as_link(value, prompt)
                && seen.insert(src.clone())
            {
                queue.push_back(src);
            }
        }
    }
    seen
}

/// The nodes upstream of `from` through its `model` inputs.
fn model_ancestry(prompt: &Prompt, from: &str) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut current = link_of(prompt, from, "model");
    while let Some(id) = current {
        if !seen.insert(id.clone()) {
            break;
        }
        current = link_of(prompt, &id, "model");
    }
    seen
}

fn active_samplers(prompt: &Prompt, ancestry: &HashSet<String>, exact_class: &str) -> Vec<String> {
    let mut out: Vec<String> = ancestry
        .iter()
        .filter(|id| class_lower(prompt, id) == exact_class)
        .cloned()
        .collect();
    out.sort();
    out
}

/// Whether some output reaches `target` along a path with no bypassed node.
fn has_live_output_path(prompt: &Prompt, target: &str, off: &HashSet<String>) -> bool {
    fn dfs(
        prompt: &Prompt,
        node: &str,
        target: &str,
        off: &HashSet<String>,
        seen: &mut HashSet<String>,
    ) -> bool {
        if node == target {
            return true;
        }
        if off.contains(node) || !seen.insert(node.to_string()) {
            return false;
        }
        let Some(n) = prompt.get(node) else {
            return false;
        };
        let ok = n.inputs.values().any(|value| {
            as_link(value, prompt).is_some_and(|(src, _)| dfs(prompt, &src, target, off, seen))
        });
        seen.remove(node);
        ok
    }
    prompt
        .keys()
        .filter(|id| {
            let lc = class_lower(prompt, id);
            lc.contains("saveimage") || lc.contains("previewimage")
        })
        .any(|output| dfs(prompt, output, target, off, &mut HashSet::new()))
}

/// Whether every node on the model chain upstream of `from` is live.
fn model_chain_live(prompt: &Prompt, from: &str, off: &HashSet<String>) -> bool {
    model_ancestry(prompt, from)
        .iter()
        .all(|id| !off.contains(id))
}

/// The two passes of a hires pair: `second` samples the latent `first`
/// produced through a `LatentUpscaleBy` of exactly `scale`, by `bislerp`.
fn hires_pair(prompt: &Prompt, scale: f64) -> Option<(String, String, String)> {
    let ancestry = output_ancestry(prompt);
    let samplers = active_samplers(prompt, &ancestry, "ksampler");
    if samplers.len() != 2 {
        return None;
    }
    let mut found: Vec<(String, String, String)> = Vec::new();
    for second in &samplers {
        let Some(up) = link_of(prompt, second, "latent_image") else {
            continue;
        };
        if class_lower(prompt, &up) != "latentupscaleby"
            || !num_is(prompt, &up, "scale_by", scale)
            || !str_is(prompt, &up, "upscale_method", "bislerp")
        {
            continue;
        }
        let Some(first) = link_of(prompt, &up, "samples") else {
            continue;
        };
        if samplers.contains(&first) && first != *second {
            found.push((first, up, second.clone()));
        }
    }
    if found.len() == 1 { found.pop() } else { None }
}

fn sampler_is(
    prompt: &Prompt,
    id: &str,
    steps: i64,
    cfg: f64,
    scheduler: &str,
    denoise: f64,
) -> bool {
    int_is(prompt, id, "steps", steps)
        && num_is(prompt, id, "cfg", cfg)
        && str_is(prompt, id, "scheduler", scheduler)
        && num_is(prompt, id, "denoise", denoise)
        && str_of(prompt, id, "sampler_name").is_some()
}

fn fmt_num(value: f64) -> String {
    if value == value.trunc() && value.abs() <= 9_007_199_254_740_992.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// A matched lead: the choice ids it offers and the nodes a tap may rewrite.
enum Lead {
    Turbo { first: String, second: String },
    Aesthetic { sampler: String },
    Janima { second: String },
    Krea { manga: String },
}

/// The LoRA nodes naming `file` exactly (basename, case-insensitive).
fn loras_named(prompt: &Prompt, file: &str) -> Vec<String> {
    let mut out: Vec<String> = prompt
        .iter()
        .filter(|(_, n)| {
            n.class_type.to_ascii_lowercase().contains("lora")
                && n.inputs
                    .get("lora_name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| basename_lower(name) == file)
        })
        .map(|(id, _)| id.clone())
        .collect();
    out.sort();
    out
}

/// Whether output reaches `second` sampler through a VAEDecode, then an
/// image upscale (batched or core tiled), with resize nodes allowed on
/// either side of the upscale. Any other node on the path refuses the lead.
fn krea_upscale_path(prompt: &Prompt, second: &str, bypassed: &HashSet<String>) -> bool {
    fn dfs(
        prompt: &Prompt,
        node: &str,
        phase: u8,
        second: &str,
        bypassed: &HashSet<String>,
        seen: &mut HashSet<String>,
    ) -> bool {
        if node == second {
            return phase == 2;
        }
        if bypassed.contains(node) || !seen.insert(node.to_string()) {
            return false;
        }
        let lc = class_lower(prompt, node);
        let next_phase = match phase {
            // From the output: only resize nodes may sit before the upscale.
            0 if lc.contains("resize") || lc.contains("imagescale") => 0,
            0 if lc.contains("imageupscale") => 1,
            // Between upscale and decode: resize may still appear.
            1 if lc.contains("resize") || lc.contains("imagescale") => 1,
            1 if lc.contains("vaedecode") => 2,
            // After the decode only the second sampler may follow.
            2 if lc.contains("vaedecode") => 2,
            _ if lc.contains("saveimage") || lc.contains("previewimage") => phase,
            _ => return false,
        };
        let Some(n) = prompt.get(node) else {
            return false;
        };
        let ok = n.inputs.values().any(|value| {
            as_link(value, prompt).is_some_and(|(src, _)| {
                dfs(
                    prompt,
                    &src,
                    next_phase,
                    second,
                    bypassed,
                    &mut seen.clone(),
                )
            })
        });
        seen.remove(node);
        ok
    }
    prompt
        .keys()
        .filter(|id| {
            let lc = class_lower(prompt, id);
            lc.contains("saveimage") || lc.contains("previewimage")
        })
        .any(|output| dfs(prompt, output, 0, second, bypassed, &mut HashSet::new()))
}

fn detect(prompt: &Prompt, bypassed: &[String]) -> Option<Lead> {
    let off: HashSet<String> = bypassed.iter().cloned().collect();
    let ancestry = output_ancestry(prompt);
    // Exactly one loader may name a lead checkpoint. Zero matches, two
    // loaders for one lead, or two different leads are all refused.
    let mut matched: Vec<(String, String)> = Vec::new();
    for (id, node) in prompt {
        if !node.class_type.to_ascii_lowercase().contains("loader") {
            continue;
        }
        for key in ["ckpt_name", "unet_name"] {
            if let Some(name) = node.inputs.get(key).and_then(Value::as_str) {
                let base = basename_lower(name);
                let lead = [TURBO_FILE, AESTHETIC_FILE, JANIMA_FILE, KREA_FILE]
                    .into_iter()
                    .find(|file| *file == base);
                if let Some(file) = lead {
                    matched.push((file.to_string(), id.clone()));
                }
            }
        }
    }
    if matched.len() != 1 {
        return None;
    }
    let (file, loader) = &matched[0];
    if !ancestry.contains(loader) || off.contains(loader.as_str()) {
        return None;
    }
    let live = |id: &str| ancestry.contains(id) && !off.contains(id);

    if file == TURBO_FILE {
        let (first, up, second) = hires_pair(prompt, 1.5)?;
        if !live(&first)
            || !live(&second)
            || !live(&up)
            || !sampler_is(prompt, &first, 10, 1.0, "simple", 1.0)
            || !sampler_is(prompt, &second, 5, 1.0, "simple", 0.4)
            || !model_ancestry(prompt, &first).contains(loader)
            || !model_ancestry(prompt, &second).contains(loader)
            || !model_chain_live(prompt, &first, &off)
            || !model_chain_live(prompt, &second, &off)
            || !has_live_output_path(prompt, &second, &off)
        {
            return None;
        }
        return Some(Lead::Turbo { first, second });
    }

    if file == AESTHETIC_FILE {
        let samplers = active_samplers(prompt, &ancestry, "ksampler");
        if samplers.len() != 1 {
            return None;
        }
        let sampler = &samplers[0];
        let override_node = link_of(prompt, sampler, "model")?;
        // Steps is the field a choice sets, so any whole number fits;
        // every other field must already run as the lead ran.
        let steps_ok = num(prompt, sampler, "steps").is_some_and(|v| v.fract() == 0.0);
        if !live(sampler)
            || !live(&override_node)
            || class_lower(prompt, &override_node) != "cfgoverride"
            || !num_is(prompt, &override_node, "cfg", 1.0)
            || !num_is(prompt, &override_node, "start_percent", 0.7)
            || !num_is(prompt, &override_node, "end_percent", 1.0)
            || !model_ancestry(prompt, sampler).contains(&override_node)
            || !model_ancestry(prompt, &override_node).contains(loader)
            || !model_chain_live(prompt, sampler, &off)
            || !has_live_output_path(prompt, sampler, &off)
            || !str_is(prompt, sampler, "sampler_name", "res_multistep")
            || !num_is(prompt, sampler, "cfg", 4.0)
            || !str_is(prompt, sampler, "scheduler", "simple")
            || !num_is(prompt, sampler, "denoise", 1.0)
            || !steps_ok
        {
            return None;
        }
        return Some(Lead::Aesthetic {
            sampler: sampler.clone(),
        });
    }

    if file == JANIMA_FILE {
        let loras = loras_named(prompt, JANIMA_LORA);
        if loras.len() != 1 {
            return None;
        }
        let lora = &loras[0];
        if !live(lora)
            || !num_is(prompt, lora, "strength_model", 0.8)
            || !model_ancestry(prompt, lora).contains(loader)
        {
            return None;
        }
        let (first, up, second) = hires_pair(prompt, 1.54)?;
        // The second pass denoise is the field a choice sets, so any
        // current value fits; every other pass field must match the lead.
        let second_ok = int_is(prompt, &second, "steps", 9)
            && num_is(prompt, &second, "cfg", 4.0)
            && str_is(prompt, &second, "sampler_name", "res_multistep")
            && str_is(prompt, &second, "scheduler", "simple")
            && num(prompt, &second, "denoise").is_some();
        if !live(&first)
            || !live(&second)
            || !live(&up)
            || !sampler_is(prompt, &first, 18, 4.0, "simple", 1.0)
            || !str_is(prompt, &first, "sampler_name", "res_multistep")
            || !second_ok
            || !model_chain_live(prompt, &first, &off)
            || !model_chain_live(prompt, &second, &off)
            || !has_live_output_path(prompt, &second, &off)
        {
            return None;
        }
        let first_override = link_of(prompt, &first, "model")?;
        let second_override = link_of(prompt, &second, "model")?;
        if first_override == second_override
            || !live(&first_override)
            || !live(&second_override)
            || class_lower(prompt, &first_override) != "cfgoverride"
            || class_lower(prompt, &second_override) != "cfgoverride"
            || !num_is(prompt, &first_override, "cfg", 1.0)
            || !num_is(prompt, &first_override, "start_percent", 0.55)
            || !num_is(prompt, &first_override, "end_percent", 1.0)
            || !num_is(prompt, &second_override, "cfg", 1.0)
            || !num_is(prompt, &second_override, "start_percent", 0.72)
            || !num_is(prompt, &second_override, "end_percent", 1.0)
            || !model_ancestry(prompt, &first_override).contains(lora)
            || !model_ancestry(prompt, &second_override).contains(lora)
        {
            return None;
        }
        return Some(Lead::Janima { second });
    }

    // Krea split passes.
    let mangas = loras_named(prompt, KREA_MANGA);
    let sdas = loras_named(prompt, KREA_SDA);
    if mangas.len() != 1 || sdas.len() != 1 {
        return None;
    }
    let (manga, sda) = (&mangas[0], &sdas[0]);
    if !live(manga)
        || !live(sda)
        || num(prompt, manga, "strength_model").is_none()
        || !num_is(prompt, sda, "strength_model", 1.0)
        || !model_ancestry(prompt, manga).contains(loader)
        || !model_ancestry(prompt, sda).contains(manga)
        || !model_chain_live(prompt, manga, &off)
        || !model_chain_live(prompt, sda, &off)
    {
        return None;
    }
    let samplers = active_samplers(prompt, &ancestry, "ksampleradvanced");
    if samplers.len() != 2 {
        return None;
    }
    let chained: Vec<(String, String)> = samplers
        .iter()
        .filter_map(|second| {
            let first = link_of(prompt, second, "latent_image")?;
            samplers.contains(&first).then_some((second.clone(), first))
        })
        .collect();
    if chained.len() != 1 {
        return None;
    }
    let (second, first) = &chained[0];
    let pass = |id: &str, start: i64, end: i64, noise: &str, leftover: &str| {
        int_is(prompt, id, "steps", 8)
            && num_is(prompt, id, "cfg", 1.0)
            && str_is(prompt, id, "sampler_name", "euler")
            && str_is(prompt, id, "scheduler", "beta")
            && int_is(prompt, id, "start_at_step", start)
            && int_is(prompt, id, "end_at_step", end)
            && str_is(prompt, id, "add_noise", noise)
            && str_is(prompt, id, "return_with_leftover_noise", leftover)
            && num(prompt, id, "noise_seed").is_some()
    };
    if !live(first)
        || !live(second)
        || !pass(first, 0, 2, "enable", "enable")
        || !pass(second, 2, 10000, "disable", "disable")
        || !model_ancestry(prompt, first).contains(sda)
        || !model_ancestry(prompt, second).contains(manga)
        || model_ancestry(prompt, second).contains(sda)
        || !model_chain_live(prompt, first, &off)
        || !model_chain_live(prompt, second, &off)
        || !krea_upscale_path(prompt, second, &off)
    {
        return None;
    }
    Some(Lead::Krea {
        manga: manga.clone(),
    })
}

/// The choices the draft offers right now, or none when its graph matches no
/// lead. Reading them changes nothing.
pub fn preset_choices(prompt: &Prompt, bypassed: &[String]) -> Vec<PresetChoice> {
    match detect(prompt, bypassed) {
        Some(Lead::Turbo { first, second }) => {
            let cur_first = str_of(prompt, &first, "sampler_name").unwrap_or_default();
            let cur_second = str_of(prompt, &second, "sampler_name").unwrap_or_default();
            ["er_sde", "euler_ancestral"]
                .into_iter()
                .map(|target| {
                    let selected = cur_first == target && cur_second == target;
                    let label = if selected {
                        format!("Set both samplers to {target}")
                    } else if cur_first == cur_second {
                        format!("Set both samplers to {target} (now {cur_first})")
                    } else {
                        format!("Set both samplers to {target} (now {cur_first} and {cur_second})")
                    };
                    PresetChoice {
                        id: format!("turbo-{target}"),
                        label,
                        selected,
                    }
                })
                .collect()
        }
        Some(Lead::Aesthetic { sampler }) => {
            let current = num(prompt, &sampler, "steps").unwrap_or_default();
            [24_i64, 28]
                .into_iter()
                .map(|target| {
                    let selected = current == target as f64;
                    PresetChoice {
                        id: format!("aesthetic-steps-{target}"),
                        label: if selected {
                            format!("Set steps to {target}")
                        } else {
                            format!("Set steps to {target} (now {})", fmt_num(current))
                        },
                        selected,
                    }
                })
                .collect()
        }
        Some(Lead::Janima { second }) => {
            let current = num(prompt, &second, "denoise").unwrap_or_default();
            [(0.35, "035", "0.35"), (0.45, "045", "0.45")]
                .into_iter()
                .map(|(target, suffix, shown)| {
                    let selected = current == target;
                    PresetChoice {
                        id: format!("janima-denoise-{suffix}"),
                        label: if selected {
                            format!("Set second denoise to {shown}")
                        } else {
                            format!("Set second denoise to {shown} (now {})", fmt_num(current))
                        },
                        selected,
                    }
                })
                .collect()
        }
        Some(Lead::Krea { manga }) => {
            let current = num(prompt, &manga, "strength_model").unwrap_or_default();
            [(0.3, "030", "0.30"), (0.55, "055", "0.55")]
                .into_iter()
                .map(|(target, suffix, shown)| {
                    let selected = current == target;
                    PresetChoice {
                        id: format!("krea-manga-{suffix}"),
                        label: if selected {
                            format!("Set Manga LoRA strength to {shown}")
                        } else {
                            format!(
                                "Set Manga LoRA strength to {shown} (now {})",
                                fmt_num(current)
                            )
                        },
                        selected,
                    }
                })
                .collect()
        }
        None => Vec::new(),
    }
}

/// The prompt with choice `choice_id` applied, revalidated against the graph
/// as it stands now, or `None` when the choice is unknown or its path no
/// longer fits (stale, disabled, ambiguous or off-pattern). Only the field
/// the choice names changes; every other input keeps its value.
pub fn apply_preset(prompt: &Prompt, bypassed: &[String], choice_id: &str) -> Option<Prompt> {
    let mut out = prompt.clone();
    match detect(prompt, bypassed)? {
        Lead::Turbo { first, second } => {
            let target = match choice_id {
                "turbo-er_sde" => "er_sde",
                "turbo-euler_ancestral" => "euler_ancestral",
                _ => return None,
            };
            for id in [&first, &second] {
                out.get_mut(id)?
                    .inputs
                    .insert("sampler_name".into(), Value::String(target.to_string()));
            }
        }
        Lead::Aesthetic { sampler } => {
            let steps = match choice_id {
                "aesthetic-steps-24" => 24,
                "aesthetic-steps-28" => 28,
                _ => return None,
            };
            out.get_mut(&sampler)?
                .inputs
                .insert("steps".into(), json!(steps));
        }
        Lead::Janima { second } => {
            let denoise = match choice_id {
                "janima-denoise-035" => 0.35,
                "janima-denoise-045" => 0.45,
                _ => return None,
            };
            out.get_mut(&second)?
                .inputs
                .insert("denoise".into(), json!(denoise));
        }
        Lead::Krea { manga } => {
            let strength = match choice_id {
                "krea-manga-030" => 0.3,
                "krea-manga-055" => 0.55,
                _ => return None,
            };
            out.get_mut(&manga)?
                .inputs
                .insert("strength_model".into(), json!(strength));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: Value) -> Prompt {
        serde_json::from_value(value).unwrap()
    }

    fn turbo_prompt(first_sampler: &str, second_sampler: &str) -> Prompt {
        parse(json!({
            "71": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_06b_base.safetensors"}},
            "72": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "73": {"class_type": "VAEDecode", "inputs": {"samples": ["76", 0], "vae": ["72", 0]}},
            "74": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
            "75": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "neg"}},
            "76": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["74", 0], "seed": 11, "steps": 10, "cfg": 1, "sampler_name": first_sampler, "scheduler": "simple", "denoise": 1}},
            "77": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "pos"}},
            "78": {"class_type": "UNETLoader", "inputs": {"unet_name": "One obsession_animaV5turbo.safetensors", "weight_dtype": "default"}},
            "79": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}},
            "80": {"class_type": "ImageUpscaleWithModelBatched", "inputs": {"upscale_model": ["79", 0], "images": ["73", 0], "downscale_ratio": 0.5}},
            "82": {"class_type": "PreviewImage", "inputs": {"images": ["93", 0]}},
            "91": {"class_type": "LatentUpscaleBy", "inputs": {"samples": ["76", 0], "upscale_method": "bislerp", "scale_by": 1.5}},
            "92": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["91", 0], "seed": 11, "steps": 5, "cfg": 1, "sampler_name": second_sampler, "scheduler": "simple", "denoise": 0.4}},
            "93": {"class_type": "VAEDecode", "inputs": {"samples": ["92", 0], "vae": ["72", 0]}}
        }))
    }

    fn aesthetic_prompt(steps: u32) -> Prompt {
        parse(json!({
            "71": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_06b_base.safetensors"}},
            "72": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "73": {"class_type": "VAEDecode", "inputs": {"samples": ["76", 0], "vae": ["72", 0]}},
            "74": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
            "75": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "neg"}},
            "76": {"class_type": "KSampler", "inputs": {"model": ["85", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["74", 0], "seed": 11, "steps": steps, "cfg": 4, "sampler_name": "res_multistep", "scheduler": "simple", "denoise": 1}},
            "77": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "pos"}},
            "78": {"class_type": "UNETLoader", "inputs": {"unet_name": "anima_aestheticV11.safetensors", "weight_dtype": "default"}},
            "79": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}},
            "80": {"class_type": "ImageUpscaleWithModelBatched", "inputs": {"upscale_model": ["79", 0], "images": ["73", 0], "downscale_ratio": 0.5}},
            "82": {"class_type": "PreviewImage", "inputs": {"images": ["80", 0]}},
            "85": {"class_type": "CFGOverride", "inputs": {"model": ["78", 0], "cfg": 1.0, "start_percent": 0.7, "end_percent": 1.0}}
        }))
    }

    fn janima_prompt(second_denoise: f64) -> Prompt {
        parse(json!({
            "1": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_06b_base.safetensors"}},
            "2": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "3": {"class_type": "UNETLoader", "inputs": {"unet_name": "anima_final_v2_bf16.safetensors"}},
            "4": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["3", 0], "lora_name": "BunnySlop_ANI_v777.safetensors", "strength_model": 0.8}},
            "5": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["1", 0], "text": "pos"}},
            "6": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["1", 0], "text": "neg"}},
            "7": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
            "8": {"class_type": "KSampler", "inputs": {"model": ["14", 0], "positive": ["5", 0], "negative": ["6", 0], "latent_image": ["7", 0], "seed": 11, "steps": 18, "cfg": 4, "sampler_name": "res_multistep", "scheduler": "simple", "denoise": 1}},
            "9": {"class_type": "LatentUpscaleBy", "inputs": {"samples": ["8", 0], "upscale_method": "bislerp", "scale_by": 1.54}},
            "10": {"class_type": "KSampler", "inputs": {"model": ["15", 0], "positive": ["5", 0], "negative": ["6", 0], "latent_image": ["9", 0], "seed": 11, "steps": 9, "cfg": 4, "sampler_name": "res_multistep", "scheduler": "simple", "denoise": second_denoise}},
            "11": {"class_type": "VAEDecode", "inputs": {"samples": ["10", 0], "vae": ["2", 0]}},
            "12": {"class_type": "PreviewImage", "inputs": {"images": ["11", 0]}},
            "14": {"class_type": "CFGOverride", "inputs": {"model": ["4", 0], "cfg": 1.0, "start_percent": 0.55, "end_percent": 1.0}},
            "15": {"class_type": "CFGOverride", "inputs": {"model": ["4", 0], "cfg": 1.0, "start_percent": 0.72, "end_percent": 1.0}}
        }))
    }

    fn krea_prompt(manga_strength: f64, batched: bool) -> Prompt {
        let tail = if batched {
            json!({
                "10": {"class_type": "PreviewImage", "inputs": {"images": ["12", 0]}},
                "11": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}},
                "12": {"class_type": "ImageUpscaleWithModelBatched", "inputs": {"upscale_model": ["11", 0], "images": ["9", 0], "downscale_ratio": 0.5}}
            })
        } else {
            json!({
                "10": {"class_type": "SaveImage", "inputs": {"filename_prefix": "x", "images": ["12", 0]}},
                "11": {"class_type": "ImageUpscaleWithModel", "inputs": {"image": ["9", 0], "upscale_model_name": "esrgan.safetensors"}},
                "12": {"class_type": "ImageScaleBy", "inputs": {"image": ["11", 0], "upscale_method": "lanczos", "scale_by": 0.375}}
            })
        };
        let mut value = json!({
            "1": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen3vl_4b_fp8_scaled.safetensors"}},
            "2": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "3": {"class_type": "UNETLoader", "inputs": {"unet_name": "sick_ollie_krea2_mxfp8.safetensors"}},
            "4": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["3", 0], "lora_name": "anime-sketch-style-krea-krea-2-base-epoch-11.safetensors", "strength_model": manga_strength}},
            "5": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["1", 0], "text": "pos"}},
            "6": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["1", 0], "text": ""}},
            "7": {"class_type": "EmptyLatentImage", "inputs": {"width": 1248, "height": 840, "batch_size": 1}},
            "8": {"class_type": "KSamplerAdvanced", "inputs": {"model": ["13", 0], "positive": ["5", 0], "negative": ["6", 0], "latent_image": ["7", 0], "noise_seed": 11, "steps": 8, "cfg": 1, "sampler_name": "euler", "scheduler": "beta", "start_at_step": 0, "end_at_step": 2, "add_noise": "enable", "return_with_leftover_noise": "enable"}},
            "9": {"class_type": "VAEDecode", "inputs": {"samples": ["14", 0], "vae": ["2", 0]}},
            "13": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["4", 0], "lora_name": "krea2_turbo_sda_v1.0_comfy.safetensors", "strength_model": 1.0}},
            "14": {"class_type": "KSamplerAdvanced", "inputs": {"model": ["4", 0], "positive": ["5", 0], "negative": ["6", 0], "latent_image": ["8", 0], "noise_seed": 0, "steps": 8, "cfg": 1, "sampler_name": "euler", "scheduler": "beta", "start_at_step": 2, "end_at_step": 10000, "add_noise": "disable", "return_with_leftover_noise": "disable"}}
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(tail.as_object().unwrap().clone());
        parse(value)
    }

    #[test]
    fn turbo_choices_name_both_passes_and_apply_touches_only_samplers() {
        let prompt = turbo_prompt("euler_ancestral", "euler_ancestral");
        let before = prompt.clone();
        let choices = preset_choices(&prompt, &[]);
        assert_eq!(prompt, before, "discovery changes nothing");
        assert_eq!(
            choices,
            vec![
                PresetChoice {
                    id: "turbo-er_sde".into(),
                    label: "Set both samplers to er_sde (now euler_ancestral)".into(),
                    selected: false,
                },
                PresetChoice {
                    id: "turbo-euler_ancestral".into(),
                    label: "Set both samplers to euler_ancestral".into(),
                    selected: true,
                },
            ]
        );
        let out = apply_preset(&prompt, &[], "turbo-er_sde").expect("choice applies");
        assert_eq!(out["76"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(out["92"].inputs["sampler_name"], json!("er_sde"));
        // Everything else, dead branch included, keeps its value.
        for id in ["71", "73", "79", "80", "91"] {
            assert_eq!(out[id].inputs, prompt[id].inputs, "{id}");
        }
        assert_eq!(out["76"].inputs["steps"], json!(10));
        assert_eq!(out["92"].inputs["steps"], json!(5));
        assert_eq!(out["92"].inputs["denoise"], json!(0.4));
        assert_eq!(apply_preset(&prompt, &[], "turbo-nope"), None);
        // Mixed current samplers name both in the label.
        let mixed = turbo_prompt("euler", "er_sde");
        let choices = preset_choices(&mixed, &[]);
        assert_eq!(
            choices[0].label,
            "Set both samplers to er_sde (now euler and er_sde)"
        );
        assert!(!choices[0].selected);
    }

    #[test]
    fn aesthetic_choices_change_steps_only() {
        let prompt = aesthetic_prompt(28);
        let choices = preset_choices(&prompt, &[]);
        assert_eq!(
            choices,
            vec![
                PresetChoice {
                    id: "aesthetic-steps-24".into(),
                    label: "Set steps to 24 (now 28)".into(),
                    selected: false,
                },
                PresetChoice {
                    id: "aesthetic-steps-28".into(),
                    label: "Set steps to 28".into(),
                    selected: true,
                },
            ]
        );
        let out = apply_preset(&prompt, &[], "aesthetic-steps-24").unwrap();
        assert_eq!(out["76"].inputs["steps"], json!(24));
        assert_eq!(
            out["85"].inputs, prompt["85"].inputs,
            "CFGOverride untouched"
        );
        assert_eq!(out["76"].inputs["cfg"], json!(4));
        assert_eq!(out["76"].inputs["sampler_name"], json!("res_multistep"));
    }

    #[test]
    fn janima_choices_change_second_denoise_only() {
        let prompt = janima_prompt(0.45);
        let choices = preset_choices(&prompt, &[]);
        assert_eq!(
            choices,
            vec![
                PresetChoice {
                    id: "janima-denoise-035".into(),
                    label: "Set second denoise to 0.35 (now 0.45)".into(),
                    selected: false,
                },
                PresetChoice {
                    id: "janima-denoise-045".into(),
                    label: "Set second denoise to 0.45".into(),
                    selected: true,
                },
            ]
        );
        let out = apply_preset(&prompt, &[], "janima-denoise-035").unwrap();
        assert_eq!(out["10"].inputs["denoise"], json!(0.35));
        assert_eq!(out["8"].inputs, prompt["8"].inputs, "first pass untouched");
        assert_eq!(out["4"].inputs, prompt["4"].inputs, "BunnySlop untouched");
        assert_eq!(out["14"].inputs, prompt["14"].inputs);
        assert_eq!(out["15"].inputs, prompt["15"].inputs);
    }

    #[test]
    fn krea_choices_set_manga_strength_and_preserve_sda() {
        for batched in [true, false] {
            let prompt = krea_prompt(1.0, batched);
            let choices = preset_choices(&prompt, &[]);
            assert_eq!(
                choices,
                vec![
                    PresetChoice {
                        id: "krea-manga-030".into(),
                        label: "Set Manga LoRA strength to 0.30 (now 1)".into(),
                        selected: false,
                    },
                    PresetChoice {
                        id: "krea-manga-055".into(),
                        label: "Set Manga LoRA strength to 0.55 (now 1)".into(),
                        selected: false,
                    },
                ],
                "batched={batched}"
            );
            let out = apply_preset(&prompt, &[], "krea-manga-030").unwrap();
            assert_eq!(
                out["4"].inputs["strength_model"],
                json!(0.3),
                "batched={batched}"
            );
            assert_eq!(out["13"].inputs, prompt["13"].inputs, "SDA preserved");
            assert_eq!(out["8"].inputs, prompt["8"].inputs);
            assert_eq!(out["14"].inputs, prompt["14"].inputs);
        }
        let current = krea_prompt(0.55, true);
        let choices = preset_choices(&current, &[]);
        assert!(choices[1].selected);
        assert_eq!(choices[1].label, "Set Manga LoRA strength to 0.55");
        assert_eq!(
            choices[0].label,
            "Set Manga LoRA strength to 0.30 (now 0.55)"
        );
    }

    #[test]
    fn checkpoint_match_uses_basename_case_and_either_separator() {
        let mut prompt = turbo_prompt("euler", "euler");
        prompt.get_mut("78").unwrap().inputs.insert(
            "unet_name".into(),
            json!("Diffusion_Models\\ONE OBSESSION_ANIMAV5TURBO.SAFETENSORS"),
        );
        assert_eq!(preset_choices(&prompt, &[]).len(), 2);
    }

    #[test]
    fn stale_disabled_ambiguous_and_unknown_graphs_are_refused() {
        // Disabled second pass.
        let prompt = turbo_prompt("euler", "euler");
        assert!(preset_choices(&prompt, &["92".into()]).is_empty());
        assert_eq!(apply_preset(&prompt, &["92".into()], "turbo-er_sde"), None);
        // Stale first pass steps.
        let mut stale = prompt.clone();
        stale
            .get_mut("76")
            .unwrap()
            .inputs
            .insert("steps".into(), json!(12));
        assert!(preset_choices(&stale, &[]).is_empty());
        assert_eq!(apply_preset(&stale, &[], "turbo-er_sde"), None);
        // Unknown checkpoint.
        let mut other = prompt.clone();
        other
            .get_mut("78")
            .unwrap()
            .inputs
            .insert("unet_name".into(), json!("someone_elses_model.safetensors"));
        assert!(preset_choices(&other, &[]).is_empty());
        // Ambiguous: a second loader names the same lead file.
        let mut ambiguous = prompt.clone();
        ambiguous.insert(
            "99".into(),
            crate::types::PromptNode {
                class_type: "UNETLoader".into(),
                inputs: [(
                    "unet_name".to_string(),
                    json!("One obsession_animaV5turbo.safetensors"),
                )]
                .into_iter()
                .collect(),
                _meta: None,
            },
        );
        assert!(preset_choices(&ambiguous, &[]).is_empty());
        // Krea without the upscale pass.
        let mut no_upscale = krea_prompt(0.55, true);
        no_upscale
            .get_mut("10")
            .unwrap()
            .inputs
            .insert("images".into(), json!(["9", 0]));
        assert!(preset_choices(&no_upscale, &[]).is_empty());
        // Krea without SDA on the first pass.
        let mut no_sda = krea_prompt(0.55, true);
        no_sda
            .get_mut("8")
            .unwrap()
            .inputs
            .insert("model".into(), json!(["4", 0]));
        assert!(preset_choices(&no_sda, &[]).is_empty());
        // Janima with one shared CFGOverride instead of separate paths.
        let mut shared = janima_prompt(0.45);
        shared
            .get_mut("10")
            .unwrap()
            .inputs
            .insert("model".into(), json!(["14", 0]));
        assert!(preset_choices(&shared, &[]).is_empty());
        // Aesthetic without its CFGOverride.
        let mut bare = aesthetic_prompt(28);
        bare.get_mut("76")
            .unwrap()
            .inputs
            .insert("model".into(), json!(["78", 0]));
        assert!(preset_choices(&bare, &[]).is_empty());
    }

    #[test]
    fn verified_values_and_routes_are_required() {
        fn set(prompt: &mut Prompt, id: &str, key: &str, value: Value) {
            prompt.get_mut(id).unwrap().inputs.insert(key.into(), value);
        }
        // Hires latent upscale must be bislerp (Turbo pair).
        let mut p = turbo_prompt("euler", "euler");
        set(&mut p, "91", "upscale_method", json!("lanczos"));
        assert!(preset_choices(&p, &[]).is_empty(), "turbo non-bislerp");
        // Hires latent upscale must be bislerp (Janima pair).
        let mut p = janima_prompt(0.45);
        set(&mut p, "9", "upscale_method", json!("nearest"));
        assert!(preset_choices(&p, &[]).is_empty(), "janima non-bislerp");
        // Aesthetic override must run cfg 1 from 0.70 to 1.
        for (key, value) in [
            ("cfg", json!(2.0)),
            ("start_percent", json!(0.55)),
            ("end_percent", json!(0.9)),
        ] {
            let mut p = aesthetic_prompt(28);
            set(&mut p, "85", key, value);
            assert!(
                preset_choices(&p, &[]).is_empty(),
                "aesthetic override {key}"
            );
            assert_eq!(
                apply_preset(&p, &[], "aesthetic-steps-24"),
                None,
                "aesthetic override {key}"
            );
        }
        // Janima first sampler must be res_multistep.
        let mut p = janima_prompt(0.45);
        set(&mut p, "8", "sampler_name", json!("euler"));
        assert!(preset_choices(&p, &[]).is_empty(), "janima first sampler");
        // Janima overrides must be cfg 1, first from 0.55, second from 0.72, both to 1.
        for (id, key, value) in [
            ("14", "cfg", json!(4.0)),
            ("14", "start_percent", json!(0.72)),
            ("14", "end_percent", json!(0.9)),
            ("15", "cfg", json!(4.0)),
            ("15", "start_percent", json!(0.55)),
            ("15", "end_percent", json!(0.9)),
        ] {
            let mut p = janima_prompt(0.45);
            set(&mut p, id, key, value);
            assert!(
                preset_choices(&p, &[]).is_empty(),
                "janima override {id} {key}"
            );
        }
        // Krea SDA must be enabled at strength 1.
        let mut p = krea_prompt(0.55, true);
        set(&mut p, "13", "strength_model", json!(0.5));
        assert!(preset_choices(&p, &[]).is_empty(), "krea sda strength");
        assert_eq!(apply_preset(&p, &[], "krea-manga-030"), None);
        // Krea SDA must feed the first pass only, never the second.
        let mut p = krea_prompt(0.55, true);
        set(&mut p, "14", "model", json!(["13", 0]));
        assert!(
            preset_choices(&p, &[]).is_empty(),
            "krea sda on second pass"
        );
        // A bypassed decode on the output route refuses the lead.
        let p = turbo_prompt("euler", "euler");
        assert!(
            preset_choices(&p, &["93".into()]).is_empty(),
            "turbo bypassed decode"
        );
        assert_eq!(apply_preset(&p, &["93".into()], "turbo-er_sde"), None);
        let p = aesthetic_prompt(28);
        assert!(
            preset_choices(&p, &["73".into()]).is_empty(),
            "aesthetic bypassed decode"
        );
        // A bypassed SDA refuses Krea even though the links stay.
        let p = krea_prompt(0.55, true);
        assert!(
            preset_choices(&p, &["13".into()]).is_empty(),
            "krea bypassed sda"
        );
    }

    #[test]
    fn prompt_params_prefer_the_checkpoint_over_the_upscaler_model() {
        let mut prompt = krea_prompt(0.55, true);
        // Move the upscale loader to the smallest node id: order must not
        // let its generic model_name win over the checkpoint.
        let loader = prompt.remove("11").unwrap();
        prompt.insert("0".into(), loader);
        prompt
            .get_mut("12")
            .unwrap()
            .inputs
            .insert("upscale_model".into(), json!(["0", 0]));
        let params = crate::capabilities::prompt_params(&prompt);
        let model = params
            .iter()
            .find(|(k, _)| k == "Model")
            .map(|(_, v)| v.as_str());
        assert_eq!(model, Some("sick_ollie_krea2_mxfp8"), "{params:?}");
    }
}
