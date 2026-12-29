//! Offline routing for run-format ComfyUI graphs.
pub use crate::types::ActionKind;
use crate::types::*;
use crate::workflows::{as_link, bypass_nodes, controls_for, with_input};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFamily {
    FluxKontext,
    Flux3,
    Krea2,
    MiniMaxH3Image,
    MiniMaxH3,
    Anima,
    ZImage,
    QwenEdit,
    QwenImage,
    WanImageToVideo,
    WanTextToVideo,
    Ltxv,
    HunyuanVideo,
    Svd,
    Flux,
    Sd3,
    Upscaler,
    Sdxl,
    Sd15,
    Unknown,
}

pub(crate) fn contains(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.contains(w))
}
pub fn model_family(name: &str) -> ModelFamily {
    use ModelFamily::*;
    let s = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    match s.as_str() {
        // Before Qwen: H3's text encoder is a Qwen3-VL build named for H3.
        x if x.contains("minimax") && x.contains("h3") && x.contains("image") => MiniMaxH3Image,
        x if x.contains("minimax") && x.contains("h3") => MiniMaxH3,
        // Krea 2 checkpoints and LoRAs say krea2 (with a separator or not), before
        // the Flux rule. Flux Krea dev says krea with no 2, so it stays Flux.
        x if contains(x, &["krea2", "krea_2", "krea-2", "krea 2"]) => Krea2,
        // The encoders some newer models load by name, before the broad Qwen rules.
        x if contains(x, &["qwen_3_06b", "qwen3_06b", "qwen3-0.6b"]) => Anima,
        x if contains(x, &["qwen_3_4b", "qwen3_4b", "qwen3-4b"]) => ZImage,
        // Krea 2 loads this Qwen3-VL 4B build with CLIP type krea2, before the
        // broad Qwen3-VL 4B rule that Flux 3's int8 build falls under.
        x if x.contains("qwen3vl_4b_fp8_scaled") => Krea2,
        x if x.contains("qwen3vl_4b") => Flux3,
        x if x.contains("kontext") => FluxKontext,
        x if x.contains("qwen") && x.contains("edit") => QwenEdit,
        x if x.contains("qwen") => QwenImage,
        x if x.contains("wan") && contains(x, &["i2v", "ti2v", "flf2v", "fun"]) => WanImageToVideo,
        x if x.contains("wan") => WanTextToVideo,
        x if x.contains("ltx") => Ltxv,
        x if x.contains("hunyuan") && x.contains("video") => HunyuanVideo,
        x if contains(x, &["svd", "stable_video"]) => Svd,
        x if contains(x, &["flux3", "flux-3", "flux_3", "flux.3", "flux 3"]) => Flux3,
        x if contains(x, &["z_image", "z-image", "zimage"]) => ZImage,
        // Anima is a Cosmos-based DiT, not SDXL. Animagine and other "xl" names are SDXL,
        // and AnimateDiff is a motion module.
        x if x.contains("anima")
            && !contains(x, &["animagine", "animate", "animation", "xl"]) =>
        {
            Anima
        }
        x if x.contains("flux") => Flux,
        x if x.contains("sd3") => Sd3,
        x if contains(
            x,
            &["esrgan", "realesr", "ultrasharp", "animesharp", "swinir", "superscale", "remacri"],
        )
            || matches!(x.as_bytes(), [b'0'..=b'9', b'x', ..]) =>
        {
            Upscaler
        }
        x if contains(x, &["xl", "pony", "illustrious", "noob", "animagine"]) => Sdxl,
        x if contains(x, &["sd15", "v1-5", "1.5"]) => Sd15,
        _ => Unknown,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceBinding {
    pub node_id: String,
    pub key: String,
    pub class_type: String,
    pub core_loader: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    NoOutput,
    NeedsMask,
    NeedsVideoInput,
    NeedsSeveralImages,
}
#[derive(Clone, Debug)]
pub struct WorkflowCapabilities {
    pub actions: Vec<ActionKind>,
    pub output: Option<MediaKind>,
    pub source_slot: Option<SourceBinding>,
    pub extra_image_slots: Vec<SourceBinding>,
    pub blocked: Option<Blocked>,
    pub family: ModelFamily,
}
fn output_kind(lc: &str) -> Option<MediaKind> {
    if contains(
        lc,
        &["savevideo", "savewebm", "saveanimated", "videocombine"],
    ) {
        Some(MediaKind::Video)
    } else if contains(lc, &["saveimage", "previewimage"]) {
        Some(MediaKind::Image)
    } else {
        None
    }
}
/// Minimum upstream edge counts. Visiting once also handles cycles in imported graphs.
fn distances(prompt: &Prompt) -> BTreeMap<String, usize> {
    let mut queue: VecDeque<_> = prompt
        .iter()
        .filter(|(_, n)| output_kind(&n.class_type.to_ascii_lowercase()).is_some())
        .map(|(id, _)| (id.clone(), 0))
        .collect();
    let mut seen = BTreeMap::new();
    while let Some((id, d)) = queue.pop_front() {
        if seen.contains_key(&id) {
            continue;
        }
        for v in prompt[&id].inputs.values() {
            if let Some((input, _)) = as_link(v, prompt) {
                queue.push_back((input, d + 1));
            }
        }
        seen.insert(id, d);
    }
    seen
}
/// Nodes that read an image as a structural guide (lineart, pose, depth) for a
/// new picture, rather than as the picture to rework.
const GUIDE_NODES: &[&str] = &["controlnet", "lllite", "t2iadapter"];
/// Nodes that use an image as the picture itself: encoded to a latent, edited,
/// referenced, upscaled or saved.
const SOURCE_USES: &[&str] = &[
    "vaeencode",
    "encode",
    "sampler",
    "save",
    "preview",
    "reference",
    "inpaint",
    "edit",
    "upscale",
];

/// Whether the image loaded at `loader` only reaches guide nodes (through any
/// preprocessing), so it is a saved guide of the workflow and not a source slot.
/// A take picked in the feed must never replace such an input.
fn guide_only(prompt: &Prompt, loader: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut queue = vec![loader.to_owned()];
    let mut guided = false;
    while let Some(from) = queue.pop() {
        for (id, node) in prompt {
            let reads = node
                .inputs
                .values()
                .any(|v| as_link(v, prompt).is_some_and(|(src, _)| src == from));
            if !reads || !seen.insert(id.clone()) {
                continue;
            }
            let lc = node.class_type.to_ascii_lowercase();
            if contains(&lc, GUIDE_NODES) {
                guided = true;
            } else if contains(&lc, SOURCE_USES) {
                return false;
            } else {
                queue.push(id.clone());
            }
        }
    }
    guided
}

pub fn classify(prompt: &Prompt) -> WorkflowCapabilities {
    let mut loaders = Vec::new();
    let (mut output, mut mask, mut video, mut edit, mut upscale) =
        (None, false, false, false, false);
    let mut dist = None;
    for (id, node) in prompt {
        let lc = node.class_type.to_ascii_lowercase();
        if let Some(kind) = output_kind(&lc) {
            if output != Some(MediaKind::Video) {
                output = Some(kind)
            }
        }
        mask |= lc.contains("loadimagemask");
        video |= lc.contains("loadvideo");
        if lc.contains("loadimage")
            && !lc.contains("mask")
            && node.inputs.get("image").is_some_and(Value::is_string)
            && !guide_only(prompt, id)
        {
            let title = node
                ._meta
                .as_ref()
                .and_then(|m| m.title.as_deref())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let rank = i32::from(contains(
                &title,
                &[
                    "mask",
                    "ref",
                    "style",
                    "control",
                    "pose",
                    "depth",
                    "canny",
                    "ipadapter",
                    "last",
                    "end",
                ],
            )) - i32::from(contains(
                &title,
                &["source", "input", "init", "start", "first"],
            ));
            loaders.push((
                (
                    rank,
                    dist.get_or_insert_with(|| distances(prompt))
                        .get(id)
                        .copied()
                        .unwrap_or(usize::MAX),
                    id.parse::<u64>().unwrap_or(u64::MAX),
                ),
                SourceBinding {
                    node_id: id.clone(),
                    key: "image".into(),
                    class_type: node.class_type.clone(),
                    core_loader: node.class_type == "LoadImage",
                },
            ));
        }
        edit |= contains(
            &lc,
            &[
                "inpaint",
                "kontext",
                "qwenimageedit",
                "imageedit",
                "instructpix",
                "referencelatent",
                "referencemultilatent",
                "setlatentnoisemask",
                "differentialdiffusion",
                "omnigen",
                "fluxfill",
            ],
        ) || (matches!(lc.as_str(), "minimaxh3imageconditioning" | "textencodeqwenimage21")
            // These encoders edit when a picture is wired into their image list.
            && node
                .inputs
                .iter()
                .any(|(k, v)| k.starts_with("images.") && v.is_array()))
            || node.inputs.iter().any(|(k, v)| {
                k.ends_with("_name")
                && v.as_str().is_some_and(|s| {
                    contains(
                        &s.to_ascii_lowercase(),
                        &[
                            "kontext",
                            "qwen_image_edit",
                            "qwen-image-edit",
                            "inpaint",
                            "flux1-fill",
                            "fill-dev",
                            "instruct",
                            "omnigen",
                        ],
                    )
                })
        });
        upscale |= contains(&lc, &["upscale", "supir", "seedvr", "esrgan"]);
    }
    loaders.sort_by_key(|x| x.0);
    let mut slots = loaders.into_iter().map(|(_, s)| s);
    let source_slot = slots.next();
    let extra_image_slots: Vec<_> = slots.collect();
    let mut several = false;
    let extra_ids: BTreeSet<_> = extra_image_slots
        .iter()
        .map(|s| s.node_id.as_str())
        .collect();
    for node in prompt.values() {
        for (key, value) in &node.inputs {
            if let Some((id, slot)) = as_link(value, prompt) {
                let extra = extra_ids.contains(id.as_str());
                mask |=
                    slot == 1 && (extra || source_slot.as_ref().is_some_and(|s| s.node_id == id));
                several |= extra
                    && (matches!(key.as_str(), "end_image" | "last_image" | "last_frame")
                        || node.class_type.to_ascii_lowercase().contains("firstlast"));
            }
        }
    }
    let blocked = if output.is_none() {
        Some(Blocked::NoOutput)
    } else if video {
        Some(Blocked::NeedsVideoInput)
    } else if mask {
        Some(Blocked::NeedsMask)
    } else if several {
        Some(Blocked::NeedsSeveralImages)
    } else {
        None
    };
    let actions = if blocked.is_some() {
        vec![]
    } else {
        vec![if source_slot.is_none() {
            ActionKind::Create
        } else if output == Some(MediaKind::Video) {
            ActionKind::Animate
        } else if edit {
            ActionKind::Edit
        } else if upscale {
            ActionKind::Upscale
        } else {
            ActionKind::Vary
        }]
    };
    // Match the model-control priority without constructing every widget in the graph.
    let family = ["ckpt_name", "unet_name", "model_name"]
        .into_iter()
        .find_map(|key| {
            prompt
                .values()
                .filter_map(|n| n.inputs.get(key))
                .find(|v| as_link(v, prompt).is_none())
        })
        .and_then(Value::as_str)
        .map(model_family)
        .unwrap_or(ModelFamily::Unknown);
    WorkflowCapabilities {
        actions,
        output,
        source_slot,
        extra_image_slots,
        blocked,
        family,
    }
}
pub type Overrides = BTreeMap<String, Vec<ActionKind>>;
pub fn workflow_key(w: &Workflow) -> String {
    match (&w.server, &w.server_file) {
        (Some(s), Some(f)) => format!("{s}|{f}"),
        _ => w.id.clone(),
    }
}
impl WorkflowCapabilities {
    pub fn allowed(&self, overrides: Option<&Vec<ActionKind>>) -> Vec<ActionKind> {
        if self.blocked.is_some() {
            return vec![];
        }
        overrides
            .unwrap_or(&self.actions)
            .iter()
            .copied()
            .filter(|a| a.needs_source() == self.source_slot.is_some())
            .collect()
    }
}
pub fn actions_for(w: &Workflow, overrides: &Overrides) -> Vec<ActionKind> {
    bypass_nodes(&w.prompt, &w.bypassed, &Default::default())
        .map(|p| classify(&p).allowed(overrides.get(&workflow_key(w))))
        .unwrap_or_default()
}
pub type MissingNode = String;
pub fn missing_nodes(prompt: &Prompt, defs: &NodeDefinitions) -> Vec<MissingNode> {
    if defs.is_empty() {
        return vec![];
    }
    prompt
        .values()
        .filter(|n| !defs.contains_key(&n.class_type))
        .map(|n| n.class_type.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
pub fn compatible_workflows<'a>(
    workflows: &'a [Workflow],
    action: ActionKind,
    source: Option<&GenerationResult>,
    defs: &NodeDefinitions,
    overrides: &Overrides,
    last: Option<&str>,
) -> Vec<&'a Workflow> {
    if action.needs_source() && !source.is_some_and(|r| r.media == MediaKind::Image && !r.animated)
    {
        return vec![];
    }
    let mut out: Vec<_> = workflows
        .iter()
        .filter(|w| {
            bypass_nodes(&w.prompt, &w.bypassed, defs).is_ok_and(|p| {
                missing_nodes(&p, defs).is_empty()
                    && classify(&p)
                        .allowed(overrides.get(&workflow_key(w)))
                        .contains(&action)
            })
        })
        .collect();
    out.sort_by_key(|w| {
        (
            Some(w.id.as_str()) != last,
            match w.source {
                WorkflowSource::Server => 0,
                WorkflowSource::Preset => 1,
                WorkflowSource::Imported | WorkflowSource::Result => 2,
                WorkflowSource::Starter => 3,
            },
            w.name.to_lowercase(),
        )
    });
    out
}
pub fn compatible_models(control: &Control, family: ModelFamily) -> Vec<&str> {
    control
        .options
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| family == ModelFamily::Unknown || model_family(s) == family)
        .collect()
}
#[derive(Default)]
pub struct ActionControls<'a> {
    pub width: Option<&'a Control>,
    pub height: Option<&'a Control>,
    pub strength: Option<&'a Control>,
    pub scale: Option<&'a Control>,
    pub frames: Option<&'a Control>,
    pub fps: Option<&'a Control>,
    pub seed: Option<&'a Control>,
    pub steps: Option<&'a Control>,
    pub cfg: Option<&'a Control>,
    pub guidance: Option<&'a Control>,
    pub sampler_name: Option<&'a Control>,
    pub scheduler: Option<&'a Control>,
    pub shift: Option<&'a Control>,
    pub upscale_model: Option<&'a Control>,
}
pub fn action_controls<'a>(
    action: ActionKind,
    prompt: &Prompt,
    controls: &'a [Control],
) -> ActionControls<'a> {
    let get = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| controls.iter().find(|c| c.key == *k))
    };
    let dist = distances(prompt);
    let pair = controls.iter().filter(|c| c.key == "width").find_map(|w| {
        controls
            .iter()
            .find(|c| c.node_id == w.node_id && c.key == "height")
            .map(|h| (w, h))
    });
    let strength = controls
        .iter()
        .filter(|c| {
            c.key == "denoise"
                && prompt
                    .get(&c.node_id)
                    .is_some_and(|n| n.class_type.to_ascii_lowercase().contains("sampler"))
        })
        .min_by_key(|c| dist.get(&c.node_id).copied().unwrap_or(usize::MAX))
        .or_else(|| get(&["denoise", "strength", "weight"]));
    ActionControls {
        width: pair.map(|p| p.0),
        height: pair.map(|p| p.1),
        strength,
        scale: get(&["scale_by", "upscale_by", "scale"]),
        frames: get(&["length", "num_frames", "frames", "video_frames"]),
        fps: get(&["fps", "frame_rate"]),
        seed: get(&["seed", "noise_seed"]),
        steps: get(&["steps"]),
        cfg: get(&["cfg"]),
        guidance: get(&["guidance"]),
        sampler_name: get(&["sampler_name"]),
        scheduler: get(&["scheduler"]),
        shift: get(&["shift"]),
        upscale_model: controls.iter().find(|c| {
            action == ActionKind::Upscale
                && c.key == "model_name"
                && prompt
                    .get(&c.node_id)
                    .is_some_and(|n| n.class_type.to_ascii_lowercase().contains("upscale"))
        }),
    }
}
pub fn source_value(asset: &Asset) -> Option<String> {
    if !matches!(asset.kind.as_str(), "input" | "temp" | "output")
        || asset.filename.is_empty()
        || asset.filename.contains(['/', '\\', ':', '\0'])
        || matches!(asset.filename.as_str(), "." | "..")
        || (!asset.subfolder.is_empty()
            && asset
                .subfolder
                .split('/')
                .any(|p| matches!(p, "" | "." | "..") || p.contains(['\\', ':', '\0'])))
    {
        return None;
    }
    let prefix = if asset.subfolder.is_empty() {
        String::new()
    } else {
        format!("{}/", asset.subfolder)
    };
    Some(format!("{prefix}{} [{}]", asset.filename, asset.kind))
}
pub fn bind_source(prompt: &Prompt, slot: &SourceBinding, value: &str) -> Prompt {
    with_input(prompt, &slot.node_id, &slot.key, value.into())
}
pub fn fit_dims(w: u32, h: u32, area: u32, m: u32) -> (u32, u32) {
    let m = m.max(1);
    let dim = |a: u32, b: u32| {
        (((area as f64 * a.max(1) as f64 / b.max(1) as f64).sqrt() / m as f64).round() as u32)
            .max(1)
            .saturating_mul(m)
    };
    (dim(w, h), dim(h, w))
}
pub fn video_meta(prompt: &Prompt) -> (Option<f32>, Option<u32>) {
    let scalar = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            prompt
                .values()
                .find_map(|n| n.inputs.get(*k).filter(|v| v.is_number()))
        })
    };
    (
        scalar(&["fps", "frame_rate"])
            .and_then(Value::as_f64)
            .filter(|v| *v > 0.)
            .map(|v| v as f32),
        scalar(&["length", "num_frames", "frames", "video_frames"])
            .and_then(Value::as_u64)
            .and_then(|n| n.try_into().ok()),
    )
}
pub type TakeParam = (String, String);
pub fn take_params(r: &GenerationResult) -> Vec<TakeParam> {
    let controls = controls_for(&r.prompt, &Default::default());
    let mut out = vec![];
    let mut add = |k: &str, v: String| {
        if !v.is_empty() {
            out.push((k.to_owned(), v))
        }
    };
    for (k, label) in [("Prompt", "Prompt"), ("Avoid", "Negative prompt")] {
        if let Some(c) = controls.iter().find(|c| c.label == label) {
            add(k, c.value.as_str().unwrap_or_default().into())
        }
    }
    add(
        "Action",
        r.parent.as_ref().map_or_else(
            || r.action.label().into(),
            |p| {
                format!(
                    "{} of {}",
                    r.action.label(),
                    p.chars().take(32).collect::<String>()
                )
            },
        ),
    );
    add("Workflow", r.workflow.clone());
    if let Some(s) = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
        .and_then(|c| c.value.as_str())
    {
        add(
            "Model",
            s.rsplit(['\\', '/'])
                .next()
                .unwrap_or(s)
                .trim_end_matches(".safetensors")
                .into(),
        )
    }
    let loras = r
        .prompt
        .values()
        .filter_map(|n| {
            Some(format!(
                "{} {}",
                n.inputs.get("lora_name")?.as_str()?,
                n.inputs.get("strength_model")?
            ))
        })
        .collect::<Vec<_>>();
    add("LoRAs", loras.join(", "));
    let slots = action_controls(r.action, &r.prompt, &controls);
    for (k, c) in [
        ("Seed", slots.seed),
        ("Steps", slots.steps),
        ("CFG", slots.cfg),
        ("Guidance", slots.guidance),
        ("Sampler", slots.sampler_name),
        ("Scheduler", slots.scheduler),
    ] {
        if let Some(c) = c {
            add(
                k,
                c.value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| c.value.to_string()),
            )
        }
    }
    if let Some(v) = slots.strength.and_then(|c| c.value.as_f64()) {
        add("Strength", format!("{v:.2}"))
    }
    if let Some(d) = r.dimensions {
        add("Size", format!("{} × {}", d.width, d.height))
    }
    if let (Some(f), Some(n)) = (r.frame_rate, r.frame_count) {
        if f > 0. {
            add("Length", format!("{:.1} s ({n} frames)", n as f32 / f));
            add("Frame rate", format!("{f} fps"))
        }
    }
    add(
        "Media",
        match r.media {
            MediaKind::Video => "Clip",
            MediaKind::Image if r.animated => "Animated image",
            MediaKind::Image => "Image",
            MediaKind::Audio => "Audio",
        }
        .into(),
    );
    if let Some(s) = r.duration_secs {
        add("Render time", format!("{s:.1} s"))
    }
    add("File", r.asset.filename.clone());
    out
}

/// The prompt-derived parameters of one run-format prompt (brief 4.2): the same
/// extraction `take_params` does from a take's prompt, without the take-only fields
/// (action, file, render time). Compare and the run row share this, so they agree.
pub fn prompt_params(prompt: &Prompt) -> Vec<TakeParam> {
    let controls = controls_for(prompt, &Default::default());
    let mut out: Vec<TakeParam> = Vec::new();
    let mut add = |k: &str, v: String| {
        if !v.is_empty() {
            out.push((k.to_owned(), v));
        }
    };
    for (k, label) in [("Prompt", "Prompt"), ("Avoid", "Negative prompt")] {
        if let Some(c) = controls.iter().find(|c| c.label == label) {
            add(k, c.value.as_str().unwrap_or_default().into());
        }
    }
    if let Some(s) = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
        .and_then(|c| c.value.as_str())
    {
        add(
            "Model",
            s.rsplit(['\\', '/'])
                .next()
                .unwrap_or(s)
                .trim_end_matches(".safetensors")
                .into(),
        );
    }
    let loras = prompt
        .values()
        .filter_map(|n| {
            Some(format!(
                "{} {}",
                n.inputs.get("lora_name")?.as_str()?,
                n.inputs.get("strength_model")?
            ))
        })
        .collect::<Vec<_>>();
    add("LoRAs", loras.join(", "));
    let slots = action_controls(ActionKind::Create, prompt, &controls);
    for (k, c) in [
        ("Seed", slots.seed),
        ("Steps", slots.steps),
        ("CFG", slots.cfg),
        ("Guidance", slots.guidance),
        ("Sampler", slots.sampler_name),
        ("Scheduler", slots.scheduler),
    ] {
        if let Some(c) = c {
            add(
                k,
                c.value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| c.value.to_string()),
            );
        }
    }
    if let Some(v) = slots.strength.and_then(|c| c.value.as_f64()) {
        add("Strength", format!("{v:.2}"));
    }
    let num = |key: &str| {
        controls
            .iter()
            .find(|c| c.key == key)
            .and_then(|c| c.value.as_u64())
    };
    if let (Some(w), Some(h)) = (num("width"), num("height")) {
        add("Size", format!("{w} × {h}"));
    }
    // Every remaining control (denoise, VAE, clip, ...) rides along under
    // its label, so a change to any other prompt control counts as a
    // Settings difference instead of passing unseen. Controls already
    // represented above are skipped by label and by key.
    let slot_keys: Vec<&str> = [
        slots.seed,
        slots.steps,
        slots.cfg,
        slots.guidance,
        slots.sampler_name,
        slots.scheduler,
        slots.strength,
    ]
    .into_iter()
    .flatten()
    .map(|c| c.key.as_str())
    .collect();
    let mut generic_labels: Vec<String> = Vec::new();
    for c in &controls {
        let represented = c.label == "Prompt"
            || c.label == "Negative prompt"
            || matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name" | "width" | "height")
            || slot_keys.contains(&c.key.as_str())
            || c.key == "lora_name";
        if represented || generic_labels.contains(&c.label) {
            continue;
        }
        generic_labels.push(c.label.clone());
        add(
            &c.label.clone(),
            c.value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| c.value.to_string()),
        );
    }
    out
}

/// One field in which the draft differs from a submitted run (brief 4.2). The run
/// row shows at most four of these as badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DraftField {
    Prompt,
    Avoid,
    Workflow,
    Model,
    Size,
    Quality,
    Seed,
    Loras,
    Images,
    Settings,
}

impl DraftField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prompt => "Prompt",
            Self::Avoid => "Avoid",
            Self::Workflow => "Workflow",
            Self::Model => "Model",
            Self::Size => "Size",
            Self::Quality => "Quality",
            Self::Seed => "Seed",
            Self::Loras => "LoRAs",
            Self::Images => "Images",
            Self::Settings => "Settings",
        }
    }
}

/// Fields whose draft value differs from the running job's prompt. Workflow,
/// Quality and Images are not in a prompt, so the studio adds those itself; Seed
/// is the caller's to drop when the seed mode hands out a new seed each run.
/// Any other prompt control that moved counts as Settings.
pub fn draft_diff(running: &Prompt, draft: &Prompt) -> Vec<DraftField> {
    fn get<'a>(params: &'a [TakeParam], key: &str) -> &'a str {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }
    let rp = prompt_params(running);
    let dp = prompt_params(draft);
    let mut out = Vec::new();
    let mut push = |f: DraftField| {
        if !out.contains(&f) {
            out.push(f);
        }
    };
    if get(&rp, "Prompt") != get(&dp, "Prompt") {
        push(DraftField::Prompt);
    }
    if get(&rp, "Avoid") != get(&dp, "Avoid") {
        push(DraftField::Avoid);
    }
    if get(&rp, "Model") != get(&dp, "Model") {
        push(DraftField::Model);
    }
    if get(&rp, "Size") != get(&dp, "Size") {
        push(DraftField::Size);
    }
    if get(&rp, "Seed") != get(&dp, "Seed") {
        push(DraftField::Seed);
    }
    if get(&rp, "LoRAs") != get(&dp, "LoRAs") {
        push(DraftField::Loras);
    }
    let named = ["Prompt", "Avoid", "Model", "Size", "Seed", "LoRAs"];
    let keys: BTreeSet<&str> = rp
        .iter()
        .chain(dp.iter())
        .filter(|(k, _)| !named.contains(&k.as_str()))
        .map(|(k, _)| k.as_str())
        .collect();
    if keys.iter().any(|k| get(&rp, k) != get(&dp, k)) {
        push(DraftField::Settings);
    }
    out
}
#[derive(Debug, PartialEq, Eq)]
pub struct DiffToken {
    pub text: String,
    pub changed: bool,
}
pub fn diff_tokens(a: &str, b: &str) -> (Vec<DiffToken>, Vec<DiffToken>) {
    let comma = [a, b].iter().any(|s| s.matches(',').count() >= 3);
    fn tokens(s: &str, comma: bool) -> Vec<&str> {
        if comma {
            s.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            s.split_whitespace().collect()
        }
    }
    let (a, b) = (tokens(a, comma), tokens(b, comma));
    let mark = |x: &[&str], y: &[&str]| {
        let set: BTreeSet<_> = y.iter().map(|s| s.to_lowercase()).collect();
        x.iter()
            .map(|s| DiffToken {
                text: (*s).into(),
                changed: !set.contains(&s.to_lowercase()),
            })
            .collect()
    };
    (mark(&a, &b), mark(&b, &a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{
        anime_lora_workflow, negative_prompt_text, primary_prompt_target, starter_workflows,
    };
    use serde_json::json;
    #[test]
    fn history_keeps_lineage_and_detects_animated_outputs() {
        let prompt = &starter_workflows()[4].prompt;
        let history = json!({"job":{"prompt":[0,"job",prompt,{"studio_project":"p","studio_parent":"source","studio_action":"animate"}],
            "outputs":{"1":{"images":[{"filename":"first.webp"},{"filename":"still.png"},{"filename":"clip.mp4"}],"animated":[true,false,false]}}}});
        let results = crate::workflows::results_from_history(&history, "https://local.test");
        assert_eq!(results.len(), 3);
        for r in results {
            assert_eq!(r.animated, r.asset.filename != "still.png");
            assert_eq!((r.frame_rate, r.frame_count), video_meta(prompt));
            assert_eq!(
                (r.action, r.project.as_deref(), r.parent.as_deref()),
                (ActionKind::Animate, Some("p"), Some("source"))
            );
        }
    }
    #[test]
    fn starters_and_compatible_models() {
        let defs = crate::demo::demo_definitions();
        for (w, a) in starter_workflows().iter().zip(ActionKind::ALL) {
            let c = classify(&w.prompt);
            assert_eq!(c.actions, [a]);
            assert!(missing_nodes(&w.prompt, &defs).is_empty());
            assert_eq!(
                actions_for(
                    w,
                    &[(w.id.clone(), vec![ActionKind::Create, ActionKind::Vary])].into()
                ),
                if a.needs_source() {
                    vec![ActionKind::Vary]
                } else {
                    vec![ActionKind::Create]
                }
            );
        }
        assert_eq!(
            classify(&anime_lora_workflow().prompt).actions,
            [ActionKind::Create]
        );
        for (id, a) in [
            ("starter-h3-create", ActionKind::Create),
            ("starter-h3-edit", ActionKind::Edit),
            ("starter-h3-animate", ActionKind::Animate),
            ("starter-anima-dit", ActionKind::Create),
            ("starter-krea2-create", ActionKind::Create),
            ("starter-h3-gguf-create", ActionKind::Create),
            ("starter-h3-gguf-edit", ActionKind::Edit),
            ("starter-flux3-create", ActionKind::Create),
            ("starter-flux3-edit", ActionKind::Edit),
            ("starter-zimage-create", ActionKind::Create),
            ("starter-qwen-edit", ActionKind::Edit),
            ("starter-qwen21-create", ActionKind::Create),
            ("starter-qwen21-edit", ActionKind::Edit),
            ("starter-ltx-animate", ActionKind::Animate),
            ("starter-wan22-animate", ActionKind::Animate),
        ] {
            let w = starter_workflows().into_iter().find(|w| w.id == id).unwrap();
            assert_eq!(classify(&w.prompt).actions, [a], "{id}");
            assert!(w.pinned.iter().all(|p| {
                let (n, k) = p.split_once(':').unwrap();
                w.prompt.get(n).is_some_and(|n| n.inputs.contains_key(k))
            }), "{id} pins");
            assert!(missing_nodes(&w.prompt, &defs).is_empty(), "{id}");
            assert!(crate::workflows::primary_prompt_target(&w.prompt).is_some(), "{id}");
        }
        for id in ["starter-upscale-refine", "starter-seedvr2-upscale"] {
            let w = starter_workflows().into_iter().find(|w| w.id == id).unwrap();
            assert_eq!(classify(&w.prompt).actions, [ActionKind::Upscale], "{id}");
            assert!(w.pinned.iter().all(|p| {
                let (n, k) = p.split_once(':').unwrap();
                w.prompt.get(n).is_some_and(|n| n.inputs.contains_key(k))
            }), "{id} pins");
        }
        let family = |id: &str| {
            classify(&starter_workflows().into_iter().find(|w| w.id == id).unwrap().prompt).family
        };
        assert_eq!(family("starter-upscale-refine"), ModelFamily::Anima);
        assert_eq!(family("starter-upscale"), ModelFamily::Upscaler);
        assert_eq!(family("starter-anima-dit"), ModelFamily::Anima);
        assert_eq!(family("starter-krea2-create"), ModelFamily::Krea2);
        assert_eq!(family("starter-h3-gguf-create"), ModelFamily::MiniMaxH3Image);
        assert_eq!(family("starter-zimage-create"), ModelFamily::ZImage);
        let w = &starter_workflows()[1];
        let c = controls_for(&w.prompt, &defs);
        let model = c.iter().find(|c| c.key == "ckpt_name").unwrap();
        assert_eq!(compatible_models(model, ModelFamily::Sdxl).len(), 2);
        assert_eq!(compatible_models(model, ModelFamily::Unknown).len(), 3);
    }
    #[test]
    fn flux_kontext_shared_encoder_is_positive() {
        let p = &starter_workflows()[2].prompt;
        assert_eq!(primary_prompt_target(p).unwrap().0, "20");
        assert!(negative_prompt_text(p).is_none());
    }
    #[test]
    fn loaders_and_blocked_graphs() {
        let mut p = starter_workflows()[1].prompt.clone();
        let mut style = p["10"].clone();
        style._meta.as_mut().unwrap().title = Some("Style reference".into());
        p.insert("0".into(), style);
        assert_eq!(classify(&p).source_slot.unwrap().node_id, "10");
        p.get_mut("7").unwrap().class_type = "VHS_VideoCombine".into();
        assert_eq!(classify(&p).actions, [ActionKind::Animate]);
        for (class, why) in [
            ("LoadImageMask", Blocked::NeedsMask),
            ("VHS_LoadVideo", Blocked::NeedsVideoInput),
        ] {
            p.get_mut("0").unwrap().class_type = class.into();
            assert_eq!(classify(&p).blocked, Some(why))
        }
        assert!(
            missing_nodes(&p, &crate::demo::demo_definitions()).contains(&"VHS_LoadVideo".into())
        );
    }
    #[test]
    fn binding_is_confined_to_run_copy() {
        let p = &starter_workflows()[1].prompt;
        let slot = classify(p).source_slot.unwrap();
        let mut a = crate::demo::demo_results()[0].asset.clone();
        a.filename = "frame.png".into();
        a.kind = "temp".into();
        a.subfolder = "test".into();
        assert_eq!(source_value(&a).as_deref(), Some("test/frame.png [temp]"));
        a.subfolder.clear();
        assert_eq!(source_value(&a).as_deref(), Some("frame.png [temp]"));
        let mut bound = bind_source(p, &slot, &source_value(&a).unwrap());
        assert_eq!(bound["10"].inputs["image"], "frame.png [temp]");
        bound
            .get_mut("10")
            .unwrap()
            .inputs
            .insert("image".into(), json!(""));
        assert_eq!(&bound, p);
        a.subfolder = "../input".into();
        assert_eq!(source_value(&a), None);
    }
    #[test]
    fn families_and_resolution() {
        use ModelFamily::*;
        for (name, f) in [
            ("kontext", FluxKontext),
            ("QwenImageEdit", QwenEdit),
            ("qwen", QwenImage),
            ("Wan_ti2v", WanImageToVideo),
            ("wan", WanTextToVideo),
            ("ltxv", Ltxv),
            ("hunyuan_video", HunyuanVideo),
            ("stable_video", Svd),
            ("flux", Flux),
            ("flux-3-klein-4b.safetensors", Flux3),
            ("FLUX.3-Klein", Flux3),
            ("flux1-dev.safetensors", Flux),
            ("flux1-krea-dev.safetensors", Flux),
            ("sick_ollie_krea2_mxfp8.safetensors", Krea2),
            ("krea2_turbo_fp8_scaled.safetensors", Krea2),
            ("Krea-2-Large.safetensors", Krea2),
            ("anime-sketch-style-krea-krea-2-base-epoch-11.safetensors", Krea2),
            ("qwen3vl_4b_fp8_scaled.safetensors", Krea2),
            ("minimax_h3_fl2va_pruned_int8_convrot.safetensors", MiniMaxH3),
            ("minimax_h3_ref2va_pruned_int8_convrot.safetensors", MiniMaxH3),
            ("qwen3vl_32b_minimax_h3_nvfp4_awq.safetensors", MiniMaxH3),
            ("minimax_h3_video_vae_int8_convrot.safetensors", MiniMaxH3),
            ("minimax_h3_fl2v_turbo_8step_v1.0_comfyui_bf16.safetensors", MiniMaxH3),
            ("minimax_h3_image_pruned_int8_convrot.safetensors", MiniMaxH3Image),
            ("minimax_h3_image_vae_fp16.safetensors", MiniMaxH3Image),
            ("sd35", Sd3),
            ("4x-test", Upscaler),
            ("realesr-animevideov3.pth", Upscaler),
            ("RealESRGAN_x4plus_anime_6B.pth", Upscaler),
            ("pony", Sdxl),
            ("anima-base-v1.0.safetensors", Anima),
            ("anima_aesthetic_v1.1.safetensors", Anima),
            ("Anima-Turbo-v1.1.safetensors", Anima),
            ("qwen_3_06b_base.safetensors", Anima),
            ("anima_xl_v4.safetensors", Sdxl),
            ("animagine-xl-4.0.safetensors", Sdxl),
            ("NoobAI-XL-v1.1.safetensors", Sdxl),
            ("waiIllustriousSDXL_v150.safetensors", Sdxl),
            ("mm_sd15_animatediff_v3.ckpt", Sd15),
            ("z_image_turbo_bf16.safetensors", ZImage),
            ("qwen_3_4b.safetensors", ZImage),
            ("qwen3vl_4b_int8_convrot.safetensors", Flux3),
            ("MiniMax-H3-Image-AD-Q6_K.gguf", MiniMaxH3Image),
            ("SD15", Sd15),
            ("other", Unknown),
        ] {
            assert_eq!(model_family(name), f)
        }
        assert_eq!(fit_dims(1024, 1024, 901120, 32), (960, 960));
        assert_eq!(fit_dims(896, 1152, 901120, 32), (832, 1088));
    }
    #[test]
    fn krea2_img2img_graph_classifies_as_vary() {
        let mut p = starter_workflows()
            .into_iter()
            .find(|w| w.id == "starter-krea2-create")
            .unwrap()
            .prompt;
        p.insert(
            "20".into(),
            crate::types::PromptNode {
                class_type: "LoadImage".into(),
                inputs: [("image".into(), json!("source.png [output]"))].into(),
                _meta: None,
            },
        );
        p.insert(
            "21".into(),
            crate::types::PromptNode {
                class_type: "VAEEncode".into(),
                inputs: [
                    ("pixels".into(), json!(["20", 0])),
                    ("vae".into(), json!(["3", 0])),
                ]
                .into(),
                _meta: None,
            },
        );
        p.get_mut("7").unwrap().inputs.insert("latent_image".into(), json!(["21", 0]));
        p.get_mut("7").unwrap().inputs.insert("denoise".into(), json!(0.6));
        let c = classify(&p);
        assert_eq!(c.family, ModelFamily::Krea2);
        assert_eq!(c.actions, [ActionKind::Vary]);
    }
    /// The 01-turbo-pinup recipe's only LoadImage is a lineart guide for Anima
    /// LLLite. It is a Create workflow: a take in the feed must never replace it.
    #[test]
    fn a_guide_image_is_not_a_source_slot() {
        let p: Prompt =
            serde_json::from_str(include_str!("../testdata/turbo_pinup_api.json")).unwrap();
        let c = classify(&p);
        assert_eq!(c.actions, [ActionKind::Create]);
        assert!(c.source_slot.is_none() && c.extra_image_slots.is_empty());

        // Through a preprocessor into a ControlNet it is still a guide.
        let mut cn = p.clone();
        let node = |class: &str, inputs: Value| crate::types::PromptNode {
            class_type: class.into(),
            inputs: serde_json::from_value(inputs).unwrap(),
            _meta: None,
        };
        cn.insert("20".into(), node("LineArtPreprocessor", json!({"image": ["10", 0]})));
        cn.insert(
            "21".into(),
            node("ControlNetApplyAdvanced", json!({"image": ["20", 0], "positive": ["4", 0]})),
        );
        cn.get_mut("12").unwrap().inputs.insert("image".into(), json!(["20", 0]));
        assert_eq!(classify(&cn).actions, [ActionKind::Create]);

        // The same loader also encoded as the starting latent is a real source.
        let mut img2img = p;
        img2img.insert("20".into(), node("VAEEncode", json!({"pixels": ["10", 0], "vae": ["3", 0]})));
        img2img.get_mut("7").unwrap().inputs.insert("latent_image".into(), json!(["20", 0]));
        let c = classify(&img2img);
        assert_eq!(c.actions, [ActionKind::Vary]);
        assert_eq!(c.source_slot.unwrap().node_id, "10");
    }
    #[test]
    fn diff_and_clip_metadata() {
        let (a, b) = diff_tokens(
            "cool, wet glass, blue, stone",
            "COOL, dry glass, blue, STONE",
        );
        assert_eq!(
            a.iter().map(|t| t.changed).collect::<Vec<_>>(),
            [false, true, false, false]
        );
        assert!(b[1].changed);
        let r = crate::demo::demo_results().remove(0);
        assert_eq!(video_meta(&r.prompt), (Some(24.), Some(121)));
        assert!(take_params(&r).contains(&("Length".into(), "5.0 s (121 frames)".into())));
    }
    #[test]
    fn draft_diff_names_changed_fields() {
        let base = starter_workflows()[0].prompt.clone();
        assert!(draft_diff(&base, &base).is_empty());
        let mut changed = base.clone();
        let (nid, key, _) = primary_prompt_target(&changed).unwrap();
        changed
            .get_mut(&nid)
            .unwrap()
            .inputs
            .insert(key, json!("different words"));
        assert_eq!(draft_diff(&base, &changed), [DraftField::Prompt]);
        let params = prompt_params(&base);
        assert!(params.iter().any(|(k, _)| k == "Prompt"));
        assert!(params.iter().any(|(k, _)| k == "Model"));
    }
}
