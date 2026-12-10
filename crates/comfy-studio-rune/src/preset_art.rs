//! The picture on each workflow's card. A drawn picture ships for every built-in workflow
//! (`scripts/preset-art.py` makes them from shapes and noise, so no outside art ships), and
//! once a workflow has made something the card can show that instead: the latest take, or one
//! picked with "Use as workflow cover".

use crate::state::StudioApp;
use comfy_core::types::{GenerationResult, MediaKind, Workflow};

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
mod tests {
    use super::*;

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
