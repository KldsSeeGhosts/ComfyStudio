use crate::tags::Tag;
use crate::types::{
    Asset, DeviceStats, Dimensions, GenerationResult, MediaKind, NodeDefinition, NodeDefinitions,
    NodeInputsSpec, ServerStats, SystemInfo,
};
use crate::workflows::{anime_lora_workflow, starter_workflow};
use serde_json::json;
use std::collections::BTreeMap;

pub const DEMO_SERVER: &str = "demo://workspace";

pub fn demo_stats() -> ServerStats {
    ServerStats {
        system: SystemInfo {
            os: "Linux (Tailscale GPU host)".into(),
            comfyui_version: "0.45.0".into(),
            python_version: "3.12.7".into(),
            ram_total: 64 * (1 << 30),
            ram_free: 44 * (1 << 30),
        },
        devices: vec![DeviceStats {
            name: "NVIDIA GeForce RTX 5090 (Demo)".into(),
            device_type: "cuda".into(),
            vram_total: 32 * (1 << 30),
            vram_free: (20.8 * (1u64 << 30) as f64) as u64,
        }],
    }
}

pub fn demo_definitions() -> NodeDefinitions {
    let mut defs = NodeDefinitions::new();
    defs.insert(
        "CheckpointLoaderSimple".into(),
        NodeDefinition {
            display_name: Some("Load Checkpoint".into()),
            category: Some("loaders".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([(
                    "ckpt_name".into(),
                    json!([[
                        "sd_xl_base_1.0.safetensors",
                        "anima_xl_v4.safetensors",
                        "flux1_dev_fp8.safetensors"
                    ]]),
                )]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["MODEL".into(), "CLIP".into(), "VAE".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "CLIPTextEncode".into(),
        NodeDefinition {
            display_name: Some("CLIP Text Encode (Prompt)".into()),
            category: Some("conditioning".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    ("text".into(), json!(["STRING", { "multiline": true }])),
                    ("clip".into(), json!(["CLIP"])),
                ]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["CONDITIONING".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "EmptyLatentImage".into(),
        NodeDefinition {
            display_name: Some("Empty Latent Image".into()),
            category: Some("latent".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    (
                        "width".into(),
                        json!(["INT", { "min": 64, "max": 4096, "step": 64 }]),
                    ),
                    (
                        "height".into(),
                        json!(["INT", { "min": 64, "max": 4096, "step": 64 }]),
                    ),
                    (
                        "batch_size".into(),
                        json!(["INT", { "min": 1, "max": 16, "step": 1 }]),
                    ),
                ]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["LATENT".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "KSampler".into(),
        NodeDefinition {
            display_name: Some("KSampler".into()),
            category: Some("sampling".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    ("model".into(), json!(["MODEL"])),
                    ("positive".into(), json!(["CONDITIONING"])),
                    ("negative".into(), json!(["CONDITIONING"])),
                    ("latent_image".into(), json!(["LATENT"])),
                    ("seed".into(), json!(["INT", { "min": 0 }])),
                    (
                        "steps".into(),
                        json!(["INT", { "min": 1, "max": 100, "step": 1 }]),
                    ),
                    (
                        "cfg".into(),
                        json!(["FLOAT", { "min": 0.0, "max": 30.0, "step": 0.5 }]),
                    ),
                    (
                        "sampler_name".into(),
                        json!([["euler", "euler_ancestral", "dpmpp_2m", "dpmpp_sde", "heun"]]),
                    ),
                    (
                        "scheduler".into(),
                        json!([["normal", "karras", "sgm_uniform", "simple", "beta"]]),
                    ),
                    (
                        "denoise".into(),
                        json!(["FLOAT", { "min": 0.0, "max": 1.0, "step": 0.05 }]),
                    ),
                ]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["LATENT".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "LoraLoader".into(),
        NodeDefinition {
            display_name: Some("Load LoRA".into()),
            category: Some("loaders".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    ("model".into(), json!(["MODEL"])),
                    ("clip".into(), json!(["CLIP"])),
                    (
                        "lora_name".into(),
                        json!([[
                            "ink_wash_lighting.safetensors",
                            "kodak_vision3_grain.safetensors",
                            "architectural_detail_v2.safetensors",
                            "BunnySlop_anima_v1.safetensors"
                        ]]),
                    ),
                    (
                        "strength_model".into(),
                        json!(["FLOAT", { "min": -2.0, "max": 2.0, "step": 0.05 }]),
                    ),
                    (
                        "strength_clip".into(),
                        json!(["FLOAT", { "min": -2.0, "max": 2.0, "step": 0.05 }]),
                    ),
                ]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["MODEL".into(), "CLIP".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "VAEDecode".into(),
        NodeDefinition {
            display_name: Some("VAE Decode".into()),
            category: Some("latent".into()),
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    ("samples".into(), json!(["LATENT"])),
                    ("vae".into(), json!(["VAE"])),
                ]),
                optional: BTreeMap::new(),
            },
            output: Some(vec!["IMAGE".into()]),
            ..Default::default()
        },
    );
    defs.insert(
        "SaveImage".into(),
        NodeDefinition {
            display_name: Some("Save Image".into()),
            category: Some("image".into()),
            output_node: true,
            input: NodeInputsSpec {
                required: BTreeMap::from([
                    ("images".into(), json!(["IMAGE"])),
                    ("filename_prefix".into(), json!(["STRING"])),
                ]),
                optional: BTreeMap::new(),
            },
            ..Default::default()
        },
    );
    defs.insert(
        "PreviewImage".into(),
        NodeDefinition {
            display_name: Some("Preview Image".into()),
            category: Some("image".into()),
            output_node: true,
            input: NodeInputsSpec {
                required: BTreeMap::from([("images".into(), json!(["IMAGE"]))]),
                optional: BTreeMap::new(),
            },
            ..Default::default()
        },
    );
    for workflow in crate::workflows::starter_workflows().into_iter().skip(1) {
        for node in workflow.prompt.values() {
            let def = defs.entry(node.class_type.clone()).or_default();
            for (key, value) in &node.inputs {
                let spec = match key.as_str() {
                    "guidance" => json!(["FLOAT",{"min":0,"max":100,"step":0.1}]),
                    "scale_by" => json!(["FLOAT",{"min":0.01,"max":8,"step":0.01}]),
                    "shift" => json!(["FLOAT",{"min":0,"max":100,"step":0.01}]),
                    "length" => json!(["INT",{"min":1,"max":1024,"step":4}]),
                    "width" | "height" => json!(["INT",{"min":32,"max":4096,"step":32}]),
                    "fps" => json!(["INT",{"min":1,"max":120,"step":1}]),
                    "unet_name" => json!([[
                        "flux1-dev-kontext_fp8_scaled.safetensors",
                        "flux1-kontext-fp16.safetensors",
                        "wan2.2_ti2v_5B_fp16.safetensors",
                        "wan2.2_ti2v_5B_fp8.safetensors"
                    ]]),
                    "model_name" => json!([[
                        "RealESRGAN_x4plus.pth",
                        "RealESRGAN_x4plus_anime_6B.pth",
                        "4x-UltraSharp.pth",
                        "anima_xl_v4.safetensors"
                    ]]),
                    "sampler_name" | "clip_name" | "clip_name1" | "clip_name2" | "vae_name"
                        if def.input.required.contains_key(key) =>
                    {
                        let opts = def
                            .input
                            .required
                            .get_mut(key)
                            .and_then(|v| v.get_mut(0))
                            .and_then(|v| v.as_array_mut());
                        if let Some(opts) = opts
                            && !opts.contains(value)
                        {
                            opts.push(value.clone())
                        }
                        continue;
                    }
                    "sampler_name" | "clip_name" | "clip_name1" | "clip_name2" | "vae_name" => {
                        json!([[value]])
                    }
                    _ if value.is_number() => json!(["INT"]),
                    _ if value.is_array() => json!([key.to_uppercase()]),
                    _ => json!(["STRING"]),
                };
                def.input.required.entry(key.clone()).or_insert(spec);
            }
        }
    }
    defs
}

pub fn demo_tags() -> Vec<Tag> {
    let csv = "\
tag,category,count,alias
1girl,0,5400000,\"solo_girl\"
solo,0,4900000,\"\"
cinematic_lighting,0,980000,\"film_lighting\"
rain_reflections,0,410000,\"wet_street\"
observatory,0,185000,\"dome\"
cel_shading,0,620000,\"anime_shading\"
35mm_film,5,540000,\"analog_film\"
architectural_courtyard,0,92000,\"courtyard\"
warm_lantern_light,0,128000,\"lanterns\"
ink_wash,1,210000,\"sumi_e\"
";
    crate::tags::parse_tag_csv(csv)
}

pub fn demo_results() -> Vec<GenerationResult> {
    let wf_a = starter_workflow();
    let wf_b = anime_lora_workflow();
    let mut results=vec![
        GenerationResult {
            id: "demo|run-04|7|/courtyard_dusk_0004.png".into(),
            prompt_id: "run-04".into(),
            node_id: "7".into(),
            asset: Asset {
                filename: "courtyard_dusk_0004.png".into(),
                subfolder: "ComfyStudio".into(),
                kind: "output".into(),
                revision: Some("run-04".into()),
            },
            prompt: wf_a.prompt.clone(),
            title: "cinematic architectural courtyard at dusk, warm lantern light, rain reflections on slate stone, 35mm film".into(),
            workflow: wf_a.name.clone(),
            created: 1_763_200_400_000,
            duration_secs: Some(4.2),
            dimensions: Some(Dimensions { width: 1024, height: 1024 }),
            media: MediaKind::Image,
            server: DEMO_SERVER.into(),
            by_studio: true,
            action: Default::default(), parent: None, project: None, animated: false,
            frame_rate: None, frame_count: None, input_ref: None,
        },
        GenerationResult {
            id: "demo|run-03|7|/observatory_starlight_0003.png".into(),
            prompt_id: "run-03".into(),
            node_id: "7".into(),
            asset: Asset {
                filename: "observatory_starlight_0003.png".into(),
                subfolder: "ComfyStudio/Anima".into(),
                kind: "output".into(),
                revision: Some("run-03".into()),
            },
            prompt: wf_b.prompt.clone(),
            title: "1girl, solo, observatory dome, starlight, brass telescope, cel shading, crisp lineart".into(),
            workflow: wf_b.name.clone(),
            created: 1_763_199_800_000,
            duration_secs: Some(3.6),
            dimensions: Some(Dimensions { width: 896, height: 1152 }),
            media: MediaKind::Image,
            server: DEMO_SERVER.into(),
            by_studio: true,
            action: Default::default(), parent: None, project: None, animated: false,
            frame_rate: None, frame_count: None, input_ref: None,
        },
        GenerationResult {
            id: "demo|run-02|7|/amber_glass_study_0002.png".into(),
            prompt_id: "run-02".into(),
            node_id: "7".into(),
            asset: Asset {
                filename: "amber_glass_study_0002.png".into(),
                subfolder: "ComfyStudio".into(),
                kind: "temp".into(),
                revision: Some("run-02".into()),
            },
            prompt: wf_a.prompt.clone(),
            title: "brutalist concrete atrium, morning fog beams, shallow depth of field, medium format".into(),
            workflow: wf_a.name.clone(),
            created: 1_763_198_900_000,
            duration_secs: Some(4.0),
            dimensions: Some(Dimensions { width: 1216, height: 832 }),
            media: MediaKind::Image,
            server: DEMO_SERVER.into(),
            by_studio: true,
            action: Default::default(), parent: None, project: None, animated: false,
            frame_rate: None, frame_count: None, input_ref: None,
        },
        GenerationResult {
            id: "demo|run-01|7|/Alpine_ridge_0001.png".into(),
            prompt_id: "run-01".into(),
            node_id: "7".into(),
            asset: Asset {
                filename: "alpine_ridge_0001.png".into(),
                subfolder: "ComfyStudio".into(),
                kind: "output".into(),
                revision: Some("run-01".into()),
            },
            prompt: wf_a.prompt,
            title: "granite alpine pass after first snow, overcast silver sky, Fujifilm Provia".into(),
            workflow: "SDXL Studio".into(),
            created: 1_763_197_200_000,
            duration_secs: Some(4.5),
            dimensions: Some(Dimensions { width: 1344, height: 768 }),
            media: MediaKind::Image,
            server: DEMO_SERVER.into(),
            by_studio: true,
            action: Default::default(), parent: None, project: None, animated: false,
            frame_rate: None, frame_count: None, input_ref: None,
        },
    ];
    let workflows = crate::workflows::starter_workflows();
    for (index, action, source, suffix) in [
        (5, crate::types::ActionKind::Vary, "run-04", "png"),
        (6, crate::types::ActionKind::Upscale, "run-03", "png"),
        (7, crate::types::ActionKind::Animate, "run-05", "mp4"),
    ] {
        let parent = results.iter().find(|r| r.prompt_id == source).unwrap();
        let wf = &workflows[action as usize];
        let mut take = parent.clone();
        take.parent = Some(parent.id.clone());
        take.action = action;
        take.prompt_id = format!("run-{index:02}");
        take.asset.filename = format!("studio_{index:04}.{suffix}");
        take.asset.revision = Some(take.prompt_id.clone());
        take.id = format!("demo|{}|7|/{}", take.prompt_id, take.asset.filename);
        take.workflow = wf.name.clone();
        take.prompt = wf.prompt.clone();
        if let Some(n) = take.prompt.get_mut("10") {
            n.inputs.insert(
                "image".into(),
                json!(crate::capabilities::source_value(&parent.asset).unwrap()),
            );
        }
        if let Some((id, key, _)) = crate::workflows::primary_prompt_target(&take.prompt) {
            take.prompt
                .get_mut(&id)
                .unwrap()
                .inputs
                .insert(key, json!(take.title));
        }
        if let Some(n) = take.prompt.get_mut("5") {
            n.inputs.insert("seed".into(), json!(918204 + index));
        }
        take.created = 1_763_200_400_000 + index * 1000;
        if action == crate::types::ActionKind::Upscale {
            take.dimensions = parent.dimensions.map(|d| Dimensions {
                width: d.width * 2,
                height: d.height * 2,
            })
        }
        if action == crate::types::ActionKind::Animate {
            take.dimensions = Some(Dimensions {
                width: 1280,
                height: 704,
            });
            take.animated = true;
            take.media = MediaKind::Video;
            take.frame_rate = Some(24.);
            take.frame_count = Some(121)
        }
        results.insert(0, take);
    }
    results
}

/// Generates a rich procedural RGBA preview raster (for demo workspace and developing steps).
pub fn procedural_artwork_rgba(width: u32, height: u32, variant: usize, progress: f32) -> Vec<u8> {
    procedural_frame_rgba(
        width,
        height,
        &DemoArt {
            variant,
            jitter: 0.,
            frames: 1,
        },
        progress,
        0.,
    )
}
#[derive(Clone, Copy, Debug)]
pub struct DemoArt {
    pub variant: usize,
    pub jitter: f32,
    pub frames: u32,
}
pub fn procedural_frame_rgba(
    width: u32,
    height: u32,
    art: &DemoArt,
    progress: f32,
    phase: f32,
) -> Vec<u8> {
    let variant = art.variant;
    let phase = phase * std::f32::consts::TAU;
    let water = 0.64 + phase.sin() * 0.025;
    let palettes: [([f32; 3], [f32; 3], [f32; 3]); 4] = [
        ([0.11, 0.14, 0.21], [0.78, 0.45, 0.27], [0.22, 0.31, 0.42]),
        ([0.08, 0.10, 0.22], [0.38, 0.56, 0.86], [0.85, 0.68, 0.42]),
        ([0.15, 0.15, 0.16], [0.72, 0.54, 0.36], [0.34, 0.38, 0.36]),
        ([0.14, 0.18, 0.24], [0.58, 0.68, 0.78], [0.86, 0.88, 0.91]),
    ];
    let (bg, glow, mid) = palettes[variant % palettes.len()];
    let clarity = progress.clamp(0.15, 1.0);
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);

    for y in 0..height {
        let ny = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let nx = x as f32 / width.max(1) as f32;
            let dx = nx - 0.52 - art.jitter.clamp(-0.12, 0.12);
            let dy = ny - 0.44;
            let radial = (1.0 - (dx * dx * 2.4 + dy * dy * 2.8).sqrt()).clamp(0.0, 1.0);
            let horizon = (1.0 - ((ny - water).abs() * 4.2)).clamp(0.0, 1.0);
            let wave = ((nx * 14.0 + variant as f32 * 1.7 + art.jitter).sin() * 0.5 + 0.5)
                * ((ny * 9.0).cos() * 0.5 + 0.5);
            let arch = if ny > water {
                let ripple = ((nx * 42.0 + (ny - water) * 80.0 + phase).sin() * 0.08) * clarity;
                0.78 + ripple
            } else {
                1.0
            };

            let r = (bg[0] * (1.0 - ny * 0.35)
                + mid[0] * (ny * 0.55)
                + glow[0] * (radial * 0.68 + horizon * 0.25 * clarity)
                + wave * 0.06 * clarity)
                * arch;
            let g = (bg[1] * (1.0 - ny * 0.35)
                + mid[1] * (ny * 0.55)
                + glow[1] * (radial * 0.62 + horizon * 0.22 * clarity)
                + wave * 0.05 * clarity)
                * arch;
            let b = (bg[2] * (1.0 - ny * 0.30)
                + mid[2] * (ny * 0.55)
                + glow[2] * (radial * 0.52 + horizon * 0.18 * clarity)
                + wave * 0.05 * clarity)
                * arch;

            bytes.push((r.clamp(0.0, 1.0) * 255.0) as u8);
            bytes.push((g.clamp(0.0, 1.0) * 255.0) as u8);
            bytes.push((b.clamp(0.0, 1.0) * 255.0) as u8);
            bytes.push(255);
        }
    }
    bytes
}
