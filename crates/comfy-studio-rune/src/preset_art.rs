//! The picture on each workflow's card. A drawn picture ships for every built-in workflow
//! (`scripts/preset-art.py` makes them from shapes and noise, so no outside art ships), and
//! once a workflow has made something the card can show that instead: the latest take, or one
//! picked with "Use as workflow cover".

use crate::state::StudioApp;
use base64::{Engine, engine::general_purpose::STANDARD};
use comfy_core::server_files::userdata_route;
use comfy_core::types::{GenerationResult, MediaKind, Workflow};
use image::ImageDecoder;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const MAX_MANIFEST_BYTES: usize = 3 * 1024 * 1024;
const MAX_JPEG_BYTES: usize = 256 * 1024;
const MAX_EDGE: u32 = 2048;
// Bound the whole decoded set to 128 MiB even for highly compressible JPEGs.
const MAX_PIXELS: u64 = 32 * 1024 * 1024;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    // A malformed value should only cost this card its picture.
    covers: BTreeMap<String, serde_json::Value>,
}

/// In-memory only. A sync with identical contents reuses the same Rune pixels.
#[derive(Clone, Default)]
pub struct ComparisonCovers {
    server: String,
    digest: [u8; 32],
    pub images: Arc<BTreeMap<String, rune::Pixels>>,
}

impl ComparisonCovers {
    pub fn decode(server: &str, text: &str, previous: Self) -> Self {
        if text.len() > MAX_MANIFEST_BYTES {
            return Self::default();
        }
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        if previous.server == server && previous.digest == digest {
            return previous;
        }
        let Ok(Manifest { version: 1, covers }) = serde_json::from_str(text) else {
            return Self::default();
        };
        let mut remaining = MAX_PIXELS;
        let mut images = BTreeMap::new();
        for (path, value) in covers {
            let path = path.replace('\\', "/");
            if path.starts_with("workflows/")
                && comfy_core::client::user_file(&userdata_route(&path, None)).is_some()
                && let Some(encoded) = value.as_str()
                && let Some(pixels) = decode_jpeg(encoded, &mut remaining)
            {
                images.insert(path, pixels);
            }
        }
        Self {
            server: server.to_owned(),
            digest,
            images: Arc::new(images),
        }
    }
}

fn decode_jpeg(encoded: &str, remaining: &mut u64) -> Option<rune::Pixels> {
    if encoded.len() > MAX_JPEG_BYTES.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if bytes.len() > MAX_JPEG_BYTES || !bytes.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let mut decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    decoder.set_limits(limits).ok()?;
    let (width, height) = decoder.dimensions();
    *remaining = remaining.checked_sub(u64::from(width) * u64::from(height))?;
    let pixels = image::DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    Some(rune::Pixels::from_rgba(width, height, pixels.into_raw()))
}

macro_rules! art {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/presets/", $name, ".jpg")))),*]
    };
}

/// Every drawn picture, by name.
pub const ART: &[(&str, &[u8])] = art![
    "anime",
    "anime-dusk",
    "clip",
    "edit",
    "photo-city",
    "photo-dusk",
    "photo-lake",
    "photo-sign",
    "upscale",
    "upscale-photo",
    "upscale-refine",
    "vary",
];

/// Saved in `workflow_covers` to keep the drawn picture even after the workflow made takes.
pub const BUNDLED: &str = "bundled";

/// The drawn picture that suits a workflow: anime for Anima, a photo for H3 and the other
/// photoreal models, before and after for Edit and Upscale, a film frame for video.
pub fn art_for(id: &str) -> &'static str {
    match id {
        "starter-anima" | "starter-anima-dit" => "anime",
        "starter-sdxl" => "anime-dusk",
        "starter-h3-gguf-create" => "photo-dusk",
        "starter-flux3-create" => "photo-sign",
        "starter-zimage-create" => "photo-city",
        "starter-krea2-create" => "photo-city",
        "starter-vary" => "vary",
        "starter-upscale" => "upscale",
        "starter-upscale-refine" => "upscale-refine",
        "starter-seedvr2-upscale" => "upscale-photo",
        id if id.contains("edit") => "edit",
        id if id.contains("animate") => "clip",
        _ => "photo-lake",
    }
}

/// What a workflow's card shows.
pub enum Cover<'a> {
    /// A take of the user's own.
    Take(&'a GenerationResult),
    /// The drawn picture, by name.
    Drawn(&'static str),
}

/// The take that stands for a workflow: the one picked for it if it is still here, else
/// its latest still picture, unless the drawn one was asked for.
pub fn cover<'a>(s: &'a StudioApp, w: &Workflow) -> Cover<'a> {
    let pick = s.workflow_covers.get(&w.id).map(String::as_str);
    if pick == Some(BUNDLED) {
        return Cover::Drawn(art_for(&w.id));
    }
    // Demo takes are stand-ins too; the drawn picture says more than they do.
    let still = |r: &&std::sync::Arc<GenerationResult>| {
        r.media == MediaKind::Image && !r.animated && !r.id.starts_with("demo|")
    };
    if let Some(id) = pick
        && let Some(r) = s.results.iter().filter(still).find(|r| r.id == id)
    {
        return Cover::Take(r);
    }
    match s.results.iter().filter(still).filter(|r| r.workflow == w.name).max_by_key(|r| r.created) {
        Some(r) => Cover::Take(r),
        None => Cover::Drawn(art_for(&w.id)),
    }
}

/// The workflow that made a take, if it is still loaded.
pub fn workflow_of<'a>(s: &'a StudioApp, r: &GenerationResult) -> Option<&'a Workflow> {
    s.workflows.iter().find(|w| w.name == r.workflow)
}

#[cfg(test)]
pub fn test_manifest() -> String {
    serde_json::json!({
        "version": 1,
        "covers": { "workflows/nested/Picture.json": STANDARD.encode(ART[0].1) }
    }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn comparison_covers_reuse_pixels_only_on_the_same_server() {
        let text = test_manifest();
        let first = ComparisonCovers::decode("a", &text, Default::default());
        let again = ComparisonCovers::decode("a", &text, first.clone());
        assert!(Arc::ptr_eq(&first.images, &again.images));
        let other = ComparisonCovers::decode("b", &text, again);
        assert!(!Arc::ptr_eq(&first.images, &other.images));
        let empty = ComparisonCovers::decode("a", r#"{"version":1,"covers":{}}"#, first);
        assert!(empty.images.is_empty());
    }

    #[test]
    fn comparison_covers_skip_bad_entries_and_bound_decode() {
        let mut wide = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut wide)
            .encode(&vec![0; MAX_EDGE as usize + 1], MAX_EDGE + 1, 1, image::ExtendedColorType::L8)
            .unwrap();
        let art = STANDARD.encode(ART[0].1);
        let mut oversized = ART[0].1.to_vec();
        oversized.resize(MAX_JPEG_BYTES - 1, 0);
        oversized.extend_from_slice(&[0xff, 0xd9]);
        let manifest = json!({"version": 1, "covers": {
            "workflows/Nested\\Good.json": art,
            "workflows/../Other.json": art,
            "comfy-studio/recipes/Recipe.json": art,
            "workflows/Wrong.json": 1,
            "workflows/Invalid.json": "!!!",
            "workflows/NotJPEG.json": STANDARD.encode(b"not a JPEG\xff\xd9"),
            "workflows/Long.json": STANDARD.encode(oversized),
            "workflows/Wide.json": STANDARD.encode(wide)
        }});
        let covers = ComparisonCovers::decode("a", &manifest.to_string(), Default::default());
        assert_eq!(covers.images.len(), 1);
        assert!(covers.images.contains_key("workflows/Nested/Good.json"));
        let mut remaining = 1;
        assert!(decode_jpeg(&art, &mut remaining).is_none());
    }

    #[test]
    fn comparison_covers_reject_oversized_or_unknown_manifests() {
        let text = test_manifest();
        for invalid in [
            text.replace("\"version\":1", "\"version\":2"),
            format!("{text}{}", " ".repeat(MAX_MANIFEST_BYTES + 1 - text.len())),
        ] {
            assert!(ComparisonCovers::decode("a", &invalid, Default::default()).images.is_empty());
        }
    }

    #[test]
    fn every_built_in_workflow_has_drawn_art_that_ships() {
        let names: Vec<&str> = ART.iter().map(|(n, _)| *n).collect();
        for w in comfy_core::workflows::starter_workflows() {
            assert!(names.contains(&art_for(&w.id)), "{} has no art", w.id);
        }
        assert_eq!(art_for("starter-anima-dit"), "anime");
        assert_eq!(art_for("starter-krea2-create"), "photo-city");
        assert_eq!(art_for("starter-h3-edit"), "edit");
        assert_eq!(art_for("starter-h3-animate"), "clip");
        for (name, bytes) in ART {
            assert!(bytes.len() < 80_000, "{name} is {} bytes", bytes.len());
        }
    }
}
