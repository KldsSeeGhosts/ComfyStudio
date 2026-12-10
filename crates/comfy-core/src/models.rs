//! The model layer: what each kind of model is for and how hard to run it.
//!
//! A workflow's loader names a model file; `capabilities::model_family` says which
//! family the file belongs to, and this table says what that family can do and its
//! Draft and Final settings. The app's model picker and Quality chip read only this
//! table, so a new family (an editing model, a video model) plugs in with one entry
//! here and a workflow that uses it, without new UI.
use crate::capabilities::ModelFamily;
use crate::types::Prompt;
use serde::{Deserialize, Serialize};

/// Where a model shows in the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Create,
    Edit,
    Video,
    Upscale,
}

impl Section {
    pub const ALL: [Self; 4] = [Self::Create, Self::Edit, Self::Video, Self::Upscale];
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "Create",
            Self::Edit => "Edit",
            Self::Video => "Video",
            Self::Upscale => "Upscale",
        }
    }
}

/// How hard a run works: Draft is fast for exploring, Final is the model's full quality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Draft,
    #[default]
    Final,
}

impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Fast",
            Self::Final => "Full",
        }
    }
}

/// What a model can be asked to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    /// Makes an image from text.
    pub create: bool,
    /// Changes an existing image from a prompt.
    pub edit: bool,
    /// Takes extra reference images.
    pub references: bool,
    /// Makes video.
    pub video: bool,
}

impl Caps {
    /// Short tags for the picker, in a fixed order.
    pub fn tags(self) -> Vec<&'static str> {
        [
            (self.create, "Text to image"),
            (self.edit, "Edits"),
            (self.references, "References"),
            (self.video, "Video"),
        ]
        .into_iter()
        .filter_map(|(on, tag)| on.then_some(tag))
        .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelProfile {
    pub family: ModelFamily,
    /// The family's everyday name.
    pub name: &'static str,
    pub section: Section,
    pub caps: Caps,
    /// Sampler steps for a Draft run; Final keeps the workflow's own.
    pub draft_steps: u32,
}

const fn caps(create: bool, edit: bool, references: bool, video: bool) -> Caps {
    Caps {
        create,
        edit,
        references,
        video,
    }
}

/// The pixel count a family was trained at and the multiple its edges snap to. Video and
/// upscale models have none, since their size comes from the source.
pub fn native_area(family: ModelFamily) -> Option<(u32, u32)> {
    use ModelFamily::*;
    match family {
        Sd15 => Some((512 * 512, 64)),
        Sdxl | Sd3 | Flux | Flux3 | FluxKontext | Anima | ZImage => Some((1024 * 1024, 64)),
        // Krea 2 draws at 1664 x 1120 (about 1.86 MP) and upscales after. 1120 is not a
        // multiple of 64, so its edges snap to 32.
        Krea2 => Some((1664 * 1120, 32)),
        QwenImage | QwenEdit => Some((1328 * 1328, 32)),
        // H3 Image is tuned for 2048 x 2048 of area and works up to about 16 MP.
        MiniMaxH3Image => Some((2048 * 2048, 32)),
        _ => None,
    }
}

/// A family's own sizes for the five aspect presets (square, portrait, landscape, tall and
/// wide), when its native shape is not one of the usual SDXL ratios. Krea 2's landscape is
/// its native 1664 x 1120, so its presets are 2:3 and 3:2 instead of 3:4 and 4:3, each at
/// about its 1.86 MP.
pub fn native_presets(family: ModelFamily) -> Option<[(&'static str, u32, u32); 5]> {
    match family {
        ModelFamily::Krea2 => Some([
            ("1:1", 1376, 1376),
            ("2:3", 1120, 1664),
            ("3:2", 1664, 1120),
            ("16:9", 1824, 1024),
            ("9:16", 1024, 1824),
        ]),
        _ => None,
    }
}

pub fn profile(family: ModelFamily) -> ModelProfile {
    use ModelFamily::*;
    let (name, section, caps, draft_steps) = match family {
        Sdxl => ("SDXL", Section::Create, caps(true, true, false, false), 12),
        Sd15 => ("SD 1.5", Section::Create, caps(true, true, false, false), 12),
        Sd3 => ("SD 3", Section::Create, caps(true, true, false, false), 14),
        Flux => ("Flux", Section::Create, caps(true, true, false, false), 10),
        Flux3 => ("Flux 3", Section::Create, caps(true, true, false, false), 10),
        Krea2 => ("Krea 2", Section::Create, caps(true, true, false, false), 8),
        MiniMaxH3Image => ("MiniMax H3 Image", Section::Create, caps(true, true, true, false), 6),
        MiniMaxH3 => ("MiniMax H3", Section::Video, caps(true, true, true, true), 8),
        Anima => ("Anima", Section::Create, caps(true, true, false, false), 12),
        ZImage => ("Z-Image", Section::Create, caps(true, true, false, false), 8),
        QwenImage => ("Qwen Image", Section::Create, caps(true, false, false, false), 12),
        FluxKontext => ("Flux Kontext", Section::Edit, caps(false, true, true, false), 12),
        QwenEdit => ("Qwen Edit", Section::Edit, caps(false, true, true, false), 12),
        WanTextToVideo => ("Wan text to video", Section::Video, caps(true, false, false, true), 12),
        WanImageToVideo => ("Wan image to video", Section::Video, caps(false, true, false, true), 12),
        Ltxv => ("LTX Video", Section::Video, caps(true, true, false, true), 12),
        HunyuanVideo => ("Hunyuan Video", Section::Video, caps(true, false, false, true), 12),
        Svd => ("Stable Video", Section::Video, caps(false, true, false, true), 12),
        Upscaler => ("Upscaler", Section::Upscale, caps(false, false, false, false), 0),
        Unknown => ("Model", Section::Create, caps(true, false, false, false), 12),
    };
    ModelProfile {
        family,
        name,
        section,
        caps,
        draft_steps,
    }
}

/// The prompt to submit for `quality`. Final leaves it as it is. Draft lowers every
/// sampler's steps to the family's draft count (never raises them), so a Draft run is
/// the same picture made faster and the workflow itself never changes.
pub fn apply_quality(prompt: &Prompt, family: ModelFamily, quality: Quality) -> Prompt {
    let draft = profile(family).draft_steps;
    if quality == Quality::Final || draft == 0 {
        return prompt.clone();
    }
    let mut out = prompt.clone();
    for node in out.values_mut() {
        if !node.class_type.to_ascii_lowercase().contains("sampler") {
            continue;
        }
        if let Some(steps) = node.inputs.get("steps").and_then(|v| v.as_u64())
            && steps as u32 > draft
        {
            node.inputs.insert("steps".into(), draft.into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::model_family;
    use serde_json::json;

    #[test]
    fn families_land_in_the_section_a_person_would_look_in() {
        let section = |file: &str| profile(model_family(file)).section;
        assert_eq!(section("sd_xl_base_1.0.safetensors"), Section::Create);
        assert_eq!(section("flux1-kontext-dev.safetensors"), Section::Edit);
        assert_eq!(section("wan2.2_i2v_14B.safetensors"), Section::Video);
        assert_eq!(section("4x-UltraSharp.pth"), Section::Upscale);
        assert_eq!(profile(ModelFamily::QwenEdit).caps.tags(), ["Edits", "References"]);
        let krea2 = profile(ModelFamily::Krea2);
        assert_eq!(krea2.name, "Krea 2");
        assert_eq!(krea2.section, Section::Create);
        assert_eq!(krea2.caps.tags(), ["Text to image", "Edits"]);
        assert_eq!(krea2.draft_steps, 8);
        assert_eq!(native_area(ModelFamily::Krea2), Some((1664 * 1120, 32)));
    }

    #[test]
    fn draft_only_lowers_sampler_steps_and_final_changes_nothing() {
        let prompt: Prompt = serde_json::from_value(json!({
            "5": {"class_type": "KSampler", "inputs": {"steps": 30, "cfg": 6.0}},
            "6": {"class_type": "KSamplerAdvanced", "inputs": {"steps": 8}},
            "7": {"class_type": "EmptyLatentImage", "inputs": {"width": 1024, "steps": 99}}
        }))
        .unwrap();
        let draft = apply_quality(&prompt, ModelFamily::Sdxl, Quality::Draft);
        assert_eq!(draft["5"].inputs["steps"], 12);
        assert_eq!(draft["5"].inputs["cfg"], 6.0);
        assert_eq!(draft["6"].inputs["steps"], 8, "never raised");
        assert_eq!(draft["7"].inputs["steps"], 99, "not a sampler");
        assert_eq!(apply_quality(&prompt, ModelFamily::Sdxl, Quality::Final), prompt);
        assert_eq!(apply_quality(&prompt, ModelFamily::Upscaler, Quality::Draft), prompt);
    }

    #[test]
    fn draft_never_raises_turbo_steps() {
        // Anima Turbo runs at 10 steps. Draft (12 for Anima) may only lower
        // steps, so a Turbo run at 10 stays at 10 instead of rising to 12.
        let prompt: Prompt = serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "Anima-Turbo-v1.1.safetensors"}},
            "7": {"class_type": "KSampler", "inputs": {"steps": 10, "cfg": 1.0, "sampler_name": "euler", "scheduler": "simple"}}
        }))
        .unwrap();
        let draft = apply_quality(&prompt, ModelFamily::Anima, Quality::Draft);
        assert_eq!(draft["7"].inputs["steps"], 10, "never raised");
        assert_eq!(draft["7"].inputs["cfg"], 1.0, "Draft never touches CFG");
    }

    #[test]
    fn krea2_sizes_sit_at_its_native_area_in_every_shape() {
        use crate::capabilities::fit_dims;
        let (area, m) = native_area(ModelFamily::Krea2).unwrap();
        // A switch from a 1 MP model refits to Krea 2's own sizes.
        assert_eq!(fit_dims(1216, 832, area, m), (1664, 1120));
        assert_eq!(fit_dims(832, 1216, area, m), (1120, 1664));
        assert_eq!(fit_dims(1024, 1024, area, m), (1376, 1376));
        let presets = native_presets(ModelFamily::Krea2).unwrap();
        assert!(presets.contains(&("3:2", 1664, 1120)) && presets.contains(&("2:3", 1120, 1664)));
        for (name, w, h) in presets {
            assert_eq!((w % m, h % m), (0, 0), "{name}");
            let ratio = (w * h) as f64 / area as f64;
            assert!((0.95..1.05).contains(&ratio), "{name} {w}x{h} is {ratio} of native");
        }
        assert_eq!(native_presets(ModelFamily::Sdxl), None);
    }
}
